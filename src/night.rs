//! Lamps and lights: at night (as dark as the time of day makes it, `grade::Darkness`)
//! every car's head and tail lamps glow (in rain and fog by day too, dimmer:
//! `weather::look::lamps_on`), some of the houses' windows are lit, the
//! delineator posts' reflectors shine (`delineators`), and our own car's head lamps light
//! the road; day or night every car's brake lamps light while it brakes and its reverse
//! lamps (the inner part of each tail lamp, `body::model::Lamps`) while it's in reverse
//! (`looks::Lamps`), and its indicators (the outer edge of each head and tail lamp) blink
//! amber while they're on; at night our car reversing lights the ground behind it. Bloom (on the camera with post-processing, `grade`) makes them shine.
//! Purely local and cosmetic: braking, reversing and the indicators come with each car's
//! `Motion`; the blinking is each game's own.

use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::grade::Darkness;
use crate::looks::{Ghost, Looks, Motion};
use crate::scenery::{ReflectorGlow, WindowGlow};
use crate::traffic::parked::Parked;

/// How the lamps and windows glow at full dark (emissive, linear).
const HEAD_GLOW: LinearRgba = LinearRgba::rgb(16.0, 15.0, 12.0);
const TAIL_GLOW: LinearRgba = LinearRgba::rgb(3.0, 0.06, 0.03);
/// The head and tail lamps in rain and fog by day: this share of their night glow.
const IN_WEATHER: f32 = 0.45;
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
        bevy::asset::embedded_asset!(app, "shaders/lamps.wesl");
        app.add_plugins(MaterialPlugin::<LampMaterial>::default())
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, (glow, light_lamps, lights));
    }
}

/// Every car's lamp lenses are one mesh (`lenses_mesh`), drawn with one material shared by
/// every car (`Glow::lamps`): each lens's look comes from what the car's lamps show, the
/// mesh's tag (`lamp_tag`, kept by `light_lamps`), in the shader (`shaders/lamps.wesl`),
/// so lighting a lamp changes no mesh or material and many cars still batch.
pub type LampMaterial = ExtendedMaterial<StandardMaterial, LampLook>;

/// The lenses' looks (`Look`), shared by every car: a base colour and a glow each.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct LampLook {
    #[uniform(100)]
    pub looks: LampLooks,
}

/// Each `Look`'s base colour (linear) and glow (emissive, set by `glow` as dark as it is).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default)]
pub struct LampLooks {
    pub colors: [Vec4; 5],
    pub glows: [Vec4; 5],
}

/// What a lens looks like (its place in `LampLooks`): the head lamps' glow, the tail
/// lamps', braking, reversing, an indicator lit in its blink. A parked car's lenses look
/// as their lamp (head or tail) without any glow.
#[derive(Clone, Copy)]
enum Look {
    Head,
    Tail,
    Brake,
    Reverse,
    Indicator,
}

impl MaterialExtension for LampLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/lamps.wesl".into()
    }
}

/// The lamps' material, shared by every car (`visuals` puts it on).
#[derive(Resource)]
pub struct Glow {
    pub lamps: Handle<LampMaterial>,
}

/// A car's lamp lenses (the mesh of `lenses_mesh`), lit by what `car`'s `Motion` says.
#[derive(Component)]
pub struct Lenses {
    pub car: Entity,
}

/// The lenses of `lamps` as one mesh, each lens told by its vertices' colour's red (as
/// `shaders/lamps.wesl` reads it): 0 the head lamps, 1 the tail lamps' middles, 2 their
/// inner parts (the reverse lamps), 3 to 6 the indicators front left, front right, rear
/// left, rear right.
pub fn lenses_mesh(lamps: crate::body::model::Lamps) -> Mesh {
    let [fl, fr, rl, rr] = lamps.indicators;
    let mut parts = [lamps.head, lamps.tail, lamps.reverse, fl, fr, rl, rr].into_iter();
    let code = |mesh: &mut Mesh, lens: usize| {
        let n = mesh.count_vertices();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[lens as f32, 0.0, 0.0, 1.0]; n]);
    };
    let mut mesh = parts.next().expect("the head lamps");
    code(&mut mesh, 0);
    for (lens, mut part) in (1..).zip(parts) {
        code(&mut part, lens);
        mesh.merge(&part).expect("the lenses' attributes are alike");
    }
    mesh
}

/// The tag's bits (`lamp_tag`), as `shaders/lamps.wesl` reads them.
const PARKED: u32 = 1;
const BRAKING: u32 = 2;
const REVERSING: u32 = 4;
const LEFT_LIT: u32 = 8;
const RIGHT_LIT: u32 = 16;

/// What a car's lamps show, as its lenses' tag: parked (all dark), braking, reversing, and
/// each side's indicator on and `lit` in its blink.
pub(crate) fn lamp_tag(lamps: crate::looks::Lamps, parked: bool, lit: bool) -> u32 {
    if parked {
        return PARKED;
    }
    let bit = |on: bool, bit: u32| if on { bit } else { 0 };
    bit(lamps.braking, BRAKING)
        | bit(lamps.reversing, REVERSING)
        | bit(lit && lamps.indicators[0], LEFT_LIT)
        | bit(lit && lamps.indicators[1], RIGHT_LIT)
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

fn setup(mut commands: Commands, mut materials: ResMut<Assets<LampMaterial>>) {
    let color = |c: Color| c.to_linear().to_vec4();
    let looks = LampLooks {
        colors: [
            color(Color::srgb(0.95, 0.93, 0.8)),
            color(Color::srgb(0.75, 0.04, 0.03)),
            color(Color::srgb(0.9, 0.05, 0.03)),
            color(Color::srgb(0.95, 0.95, 0.92)),
            color(Color::srgb(1.0, 0.55, 0.05)),
        ],
        glows: [Vec4::ZERO; 5],
    };
    let lamps = materials.add(LampMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.2,
            ..default()
        },
        extension: LampLook { looks },
    });
    commands.insert_resource(Glow { lamps });
}

/// The lamps', windows' and reflectors' glow, when the darkness (or the weather's call for
/// lamps) changes.
#[allow(clippy::too_many_arguments)]
fn glow(
    darkness: Res<Darkness>,
    weather: Option<Res<crate::weather::look::Shown>>,
    glow: Option<Res<Glow>>,
    windows: Option<Res<WindowGlow>>,
    reflectors: Option<Res<ReflectorGlow>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lamps: ResMut<Assets<LampMaterial>>,
    mut last: Local<Option<(f32, f32)>>,
) {
    let dark = darkness.0;
    // Head and tail lamps on in rain and fog, by day too (dipped: `IN_WEATHER` of the
    // night's glow).
    let on = weather.map_or(0.0, |w| crate::weather::look::lamps_on(&w.0));
    let lit = dark.max(IN_WEATHER * on);
    if last.is_some_and(|(d, l)| (d - dark).abs() < 0.005 && (l - lit).abs() < 0.005) {
        return;
    }
    *last = Some((dark, lit));
    let mut set = |handle: &Handle<StandardMaterial>, emissive: LinearRgba| {
        if let Some(mut material) = materials.get_mut(handle) {
            material.emissive = emissive;
        }
    };
    let between = |(day, night): (LinearRgba, LinearRgba)| day * (1.0 - dark) + night * dark;
    if let Some(glow) = glow
        && let Some(mut lamps) = lamps.get_mut(&glow.lamps)
    {
        let glows = &mut lamps.extension.looks.glows;
        glows[Look::Head as usize] = (HEAD_GLOW * lit).to_vec4();
        glows[Look::Tail as usize] = (TAIL_GLOW * lit).to_vec4();
        glows[Look::Brake as usize] = between(BRAKE_GLOW).to_vec4();
        glows[Look::Reverse as usize] = between(REVERSE_GLOW).to_vec4();
        glows[Look::Indicator as usize] = between(INDICATOR_GLOW).to_vec4();
    }
    if let Some(windows) = windows {
        set(&windows.0, WINDOW_GLOW * dark);
    }
    if let Some(reflectors) = reflectors {
        set(&reflectors.0, REFLECTOR_GLOW * dark);
    }
}

/// Every car's lenses show what its lamps do (their tag, `lamp_tag`, written only when it
/// changes); a ghost's are hidden (solid on a see-through car).
pub(crate) fn light_lamps(
    time: Res<Time>,
    cars: Query<(&Motion, Has<Ghost>, Has<Parked>)>,
    mut lenses: Query<(&Lenses, &mut MeshTag, &mut Visibility)>,
) {
    let now = time.elapsed_secs_wrapped();
    for (lenses, mut tag, mut visibility) in &mut lenses {
        let Ok((motion, ghost, parked)) = cars.get(lenses.car) else {
            continue;
        };
        let lit = motion.lamps.indicators.contains(&true) && blink_lit(now, lenses.car);
        tag.set_if_neq(MeshTag::new(lamp_tag(motion.lamps, parked, lit)));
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

    /// The tag says what the lamps show: braking, reversing, each indicator while lit
    /// in its blink (both: the hazards); a parked car's are dark whatever it says.
    #[test]
    fn the_lenses_tag_says_what_the_lamps_show() {
        let lamps = |braking, reversing, indicators| crate::looks::Lamps {
            braking,
            reversing,
            indicators,
            horn: false,
        };
        let none = [false; 2];
        assert_eq!(lamp_tag(lamps(false, false, none), false, true), 0);
        assert_eq!(lamp_tag(lamps(true, false, none), false, true), BRAKING);
        let both = BRAKING | REVERSING;
        assert_eq!(lamp_tag(lamps(true, true, none), false, true), both);
        let left = [true, false];
        assert_eq!(lamp_tag(lamps(false, false, left), false, true), LEFT_LIT);
        // Dark in its blink.
        assert_eq!(lamp_tag(lamps(false, false, left), false, false), 0);
        let hazards = crate::looks::Lamps::HAZARDS;
        let all = LEFT_LIT | RIGHT_LIT;
        assert_eq!(lamp_tag(lamps(false, false, hazards), false, true), all);
        assert_eq!(lamp_tag(lamps(true, true, hazards), true, true), PARKED);
    }

    /// An indicator blinks about 1.4 times a second, every car at its own phase.
    #[test]
    fn indicators_blink_each_car_at_its_own_phase() {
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
