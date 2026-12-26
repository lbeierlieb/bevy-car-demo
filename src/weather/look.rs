//! What the weather looks like (cosmetic, local): the conditions shown (`Shown`), from
//! the weather the server told (`Connection::weather`), or a state shots hold (`Held`);
//! what they do to the time of day's light and colours (`weathered`, used by
//! `grade::apply`), to the sky dome's clouds (`sky_look`) and to the fog (`fog`); how wet
//! the roads look (`Wet`).

use bevy::prelude::*;

use super::{Conditions, Kind, Source, Timeline};
use crate::grade::Look;
use crate::graphics::Graphics;
use crate::maths::smoothstep;

pub struct WeatherLookPlugin;

impl Plugin for WeatherLookPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Shown>()
            .init_resource::<Held>()
            .init_resource::<Wet>()
            .add_plugins((
                super::rain::RainPlugin,
                super::screen::ScreenPlugin,
                super::wet::WetPlugin,
            ))
            .add_systems(Update, follow)
            .add_systems(PostUpdate, fog);
    }
}

/// A state held in place of the server's weather: only shots set it (`SKY` in `shot`).
#[derive(Resource, Default)]
pub struct Held(pub Option<Kind>);

/// The weather the sky, the light and the fog show, eased towards the told (or held)
/// one so a jump (the first word from the server, a held state) takes a moment.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Shown(pub Conditions);

impl Default for Shown {
    /// Fair weather, before a server has told its own (the start menu).
    fn default() -> Self {
        Self(Conditions {
            cover: 0.15,
            temperature: 18.0,
            ..default()
        })
    }
}

/// How wet the roads look (0 dry, 1 soaked): the physics' own wetness at the told (or
/// held) weather's game time (`Timeline::wetness`, the closed form a car's climate is set
/// from), taken up in steps (`WET_STEP`); dry before a server has told its weather and in
/// a shop's scene. The wet surfaces ease to it (`wet`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Wet(pub f32);

/// How far the roads' wetness moves before it's taken up.
const WET_STEP: f32 = 0.01;

/// How long the shown weather takes to come most of the way to a jump (s).
const EASE: f32 = 1.5;
/// How far the told weather moves (cover, rain or fog) before it's shown, and how near the
/// shown one comes before it's there.
const STEP: f32 = 0.004;

/// Follows the told weather (or the held one; fair weather in a shop's scene), and the
/// roads' wetness.
fn follow(
    time: Res<Time>,
    real: Res<Time<Real>>,
    connection: Option<Res<crate::net::Connection>>,
    away: Option<Res<crate::car::Away>>,
    held: Res<Held>,
    mut shown: ResMut<Shown>,
    mut wet: ResMut<Wet>,
) {
    let known = connection.as_ref().and_then(|c| c.weather);
    let now = real.elapsed_secs_f64();
    // The timeline shown and the game time on it.
    let timeline = match (held.0, known) {
        _ if away.is_some_and(|away| away.0) => None,
        (Some(kind), known) => Some((
            Timeline {
                seed: 0,
                source: Source::Fixed(kind),
            },
            known.map_or(12.0 * 3600.0, |k| k.game_seconds(now)),
        )),
        (None, Some(known)) => Some((known.here, known.game_seconds(now))),
        (None, None) => None,
    };
    let wanted = timeline.map_or(Shown::default().0, |(t, game)| t.at(game));
    let soaked = timeline.map_or(0.0, |(t, game)| t.wetness(game));
    if (soaked - wet.0).abs() >= WET_STEP || (soaked == 0.0) != (wet.0 == 0.0) {
        wet.0 = soaked;
    }
    let k = 1.0 - (-time.delta_secs() / EASE).exp();
    let eased = |a: f32, b: f32| {
        let v = a + (b - a) * k;
        if (v - b).abs() < STEP { b } else { v }
    };
    let was = shown.0;
    // The weather drifts a little every frame: taken up once it's moved a step (or the rain
    // starts or stops: any at all shows drops), so the sky's and the water's materials
    // aren't written every frame for it.
    let moved = [
        (was.cover, wanted.cover),
        (was.rain, wanted.rain),
        (was.fog, wanted.fog),
    ]
    .iter()
    .any(|(a, b)| (a - b).abs() >= STEP);
    if !moved && (was.rain == 0.0) == (wanted.rain == 0.0) {
        return;
    }
    let next = Conditions {
        cover: eased(was.cover, wanted.cover),
        rain: eased(was.rain, wanted.rain),
        fog: eased(was.fog, wanted.fog),
        temperature: eased(was.temperature, wanted.temperature),
    };
    if next != was {
        shown.0 = next;
    }
}

/// The clouds' share of the sky, weighted (a few clouds barely dim the sun).
fn clouded(c: &Conditions) -> f32 {
    c.cover.clamp(0.0, 1.0).powf(1.5)
}

/// The time of day's look under the weather: cloud, rain and fog take the sun's
/// strength (its shadows fade against the sky light) and its colour, grey the sky and
/// the ambient light, and flatten and desaturate the grade.
pub fn weathered(look: Look, c: &Conditions) -> Look {
    let clouds = clouded(c);
    let (rain, fog) = (c.rain.clamp(0.0, 1.0), c.fog.clamp(0.0, 1.0));
    // Under a grey sky or in fog the low sun's colours go: the light, the haze and the
    // grade's tint towards grey (at dusk they turned the fog brown and pink).
    let veiled = clouds.max(fog);
    let mut look = look;
    let grey = Vec3::new(0.9, 0.94, 1.0);
    let sun = look.sun.truncate().lerp(grey, 0.6 * veiled);
    let strength = look.sun.w * (1.0 - 0.82 * clouds - 0.08 * rain) * (1.0 - 0.75 * fog);
    look.sun = sun.extend(strength.max(0.0));
    let ambient = look.ambient.truncate().lerp(grey, 0.5 * veiled);
    look.ambient =
        ambient.extend(look.ambient.w * (1.0 + 0.05 * clouds - 0.25 * rain + 0.05 * fog));
    let sky = greyed(look.sky.truncate(), 0.8 * veiled) * (1.0 - 0.2 * clouds - 0.25 * rain);
    look.sky = sky.extend(look.sky.w);
    let g = &mut look.grade;
    g.tint = greyed(g.tint.truncate(), 0.6 * veiled).extend(g.tint.w);
    g.highlights = (g.highlights.truncate() * (1.0 - veiled)).extend(g.highlights.w);
    // Saturation, the sky's teal, the S-curve.
    g.lift.w *= 1.0 - 0.18 * clouds - 0.1 * rain - 0.1 * fog;
    g.sky.w *= 1.0 - clouds.max(fog);
    g.look.x *= 1.0 - 0.35 * clouds - 0.3 * fog;
    look
}

/// `v` a share `k` of the way to the grey of its mean.
fn greyed(v: Vec3, k: f32) -> Vec3 {
    v.lerp(Vec3::splat((v.x + v.y + v.z) / 3.0), k.clamp(0.0, 1.0))
}

/// Whether the cars' head and tail lamps are on by day: in rain and fog (0..1).
pub fn lamps_on(c: &Conditions) -> f32 {
    smoothstep((0.0, 0.06), c.rain).max(smoothstep((0.25, 0.5), c.fog))
}

/// How much the fog lamps are on (0 … 1): in fog only, day or night.
pub fn fog_lamps_on(c: &Conditions) -> f32 {
    smoothstep((0.25, 0.5), c.fog)
}

/// How dark it is for the lamps: rain and fog bring them on a little by day.
pub fn darkness(dark: f32, c: &Conditions) -> f32 {
    dark.max(0.3 * c.rain.clamp(0.0, 1.0) + 0.25 * c.fog.clamp(0.0, 1.0))
}

/// The haze at the horizon (also the fog's and the clear colour, before the time of
/// day's tint) under the weather, linear.
pub fn haze(c: &Conditions) -> Vec3 {
    let linear = |c: Color| c.to_linear().to_vec3();
    let clouds = clouded(c);
    let overcast = linear(Color::srgb(0.66, 0.7, 0.75));
    let rainy = linear(Color::srgb(0.5, 0.54, 0.58));
    let foggy = linear(Color::srgb(0.78, 0.8, 0.82));
    linear(crate::sky::HAZE)
        .lerp(overcast, 0.9 * clouds)
        .lerp(rainy, 0.8 * c.rain.clamp(0.0, 1.0))
        .lerp(foggy, c.fog.clamp(0.0, 1.0))
}

/// The sky dome's clouds: the noise level they start at, how dark they are, how much
/// the sun lights their edges, how much fog hides the sky (`sky::SkyUniforms::clouds`);
/// and how grey the clear sky has gone.
pub fn sky_look(c: &Conditions) -> (Vec4, f32) {
    let cover = c.cover.clamp(0.0, 1.0);
    let rain = c.rain.clamp(0.0, 1.0);
    let dark = 0.45 * smoothstep((0.6, 1.0), cover) + 0.55 * rain;
    let clouds = Vec4::new(
        0.64 - 0.56 * cover,
        dark.min(1.0),
        1.0 - clouded(c),
        c.fog.clamp(0.0, 1.0),
    );
    (
        clouds,
        smoothstep((0.45, 0.95), cover).max(c.fog.clamp(0.0, 1.0)),
    )
}

/// The fog: it ends at the view distance's end or the weather's visibility, whichever is
/// nearer, and rain brings its start in; above a quick travel's clouds the high air's
/// haze (`travel::clouds::ALOFT_FOG`). Written only when it changes.
fn fog(
    graphics: Res<Graphics>,
    shown: Res<Shown>,
    aloft: Option<Res<crate::travel::clouds::Aloft>>,
    mut fogs: Query<&mut DistanceFog, crate::mirrors::Fogged>,
) {
    let (start, end) = graphics.view.fog();
    let c = &shown.0;
    let end = end.min(c.visibility());
    let start = (start * (1.0 - 0.6 * c.rain.clamp(0.0, 1.0))).min(0.2 * end);
    let (start, end) = match aloft {
        Some(aloft) if aloft.above => crate::travel::clouds::ALOFT_FOG,
        _ => (start, end),
    };
    let falloff = FogFalloff::Linear { start, end };
    for mut fog in &mut fogs {
        let same = matches!(fog.falloff, FogFalloff::Linear { start: s, end: e } if s == start && e == end);
        if !same {
            fog.falloff = falloff.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(kind: Kind) -> Conditions {
        Timeline {
            seed: 0,
            source: Source::Fixed(kind),
        }
        .at(12.0 * 3600.0)
    }

    #[test]
    fn clouds_and_rain_dim_the_sun_and_grey_the_haze_but_not_the_lamps() {
        let day = Look::DAY;
        let clear = weathered(day, &held(Kind::Clear));
        let overcast = weathered(day, &held(Kind::Overcast));
        let rain = weathered(day, &held(Kind::HeavyRain));
        // Fair weather barely changes the day.
        assert!(
            (clear.sun.w - day.sun.w).abs() < 0.05 * day.sun.w,
            "{clear:?}"
        );
        // Overcast: a weak sun against the sky light (faint shadows), rain weaker still.
        assert!(overcast.sun.w < 0.4 * day.sun.w && overcast.ambient.w > day.ambient.w);
        assert!(rain.sun.w < overcast.sun.w);
        // The haze goes grey: its colours closer together.
        let spread = |v: Vec3| v.max_element() - v.min_element();
        assert!(spread(haze(&held(Kind::Overcast))) < 0.6 * spread(haze(&held(Kind::Clear))));
        // The lamps: an overcast noon stays day, rain and fog bring them on a little.
        assert_eq!(darkness(0.0, &held(Kind::Overcast)), 0.0);
        assert!(darkness(0.0, &held(Kind::HeavyRain)) > 0.2);
        assert_eq!(darkness(1.0, &held(Kind::HeavyRain)), 1.0);
        // The dome: clear has few clouds, overcast covers the sky and greys it.
        let (clear_sky, clear_grey) = sky_look(&held(Kind::Clear));
        let (overcast_sky, overcast_grey) = sky_look(&held(Kind::Overcast));
        assert!(clear_sky.x > 0.55 && overcast_sky.x < 0.2);
        assert!(clear_grey < 0.05 && overcast_grey > 0.8);
    }

    #[test]
    fn fog_and_overcast_at_dusk_go_grey_not_brown() {
        let spread = |v: Vec4| v.truncate().max_element() - v.truncate().min_element();
        let dusk = Look::DUSK;
        for kind in [Kind::Fog, Kind::Overcast] {
            let veiled = weathered(dusk, &held(kind));
            assert!(spread(veiled.sky) < 0.4 * spread(dusk.sky), "{kind:?}");
            assert!(spread(veiled.grade.tint) < 0.6 * spread(dusk.grade.tint));
        }
        // Clear, dusk keeps its colours.
        let clear = weathered(dusk, &held(Kind::Clear));
        assert!(spread(clear.sky) > 0.8 * spread(dusk.sky));
        // Rain and fog put the lamps on.
        assert_eq!(lamps_on(&held(Kind::Clear)), 0.0);
        assert_eq!(lamps_on(&held(Kind::Drizzle)), 1.0);
        assert_eq!(lamps_on(&held(Kind::Fog)), 1.0);
    }

    /// After a shower it's dry: the weather shown comes all the way to the told one, with
    /// no trace of rain left (any at all shows an eighth of the drops).
    #[test]
    fn the_rain_shown_stops_when_it_stops() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(1.0 / 60.0),
            ))
            .insert_resource(Held(Some(Kind::HeavyRain)))
            .init_resource::<Shown>()
            .init_resource::<Wet>()
            .add_systems(Update, follow);
        for _ in 0..20 * 60 {
            app.update();
        }
        // (The temperature isn't seen: it only comes near.)
        let shown = |app: &App| {
            let c = app.world().resource::<Shown>().0;
            (c.cover, c.rain, c.fog)
        };
        let told = |kind| (held(kind).cover, held(kind).rain, held(kind).fog);
        assert_eq!(shown(&app), told(Kind::HeavyRain));
        app.world_mut().resource_mut::<Held>().0 = Some(Kind::Clear);
        for _ in 0..20 * 60 {
            app.update();
        }
        assert_eq!(shown(&app), told(Kind::Clear));
    }
}
