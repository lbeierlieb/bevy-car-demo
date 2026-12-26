//! Wet surfaces (cosmetic, local): the roads, their markings and the ground go darker and
//! glossier with the roads' wetness as shown (`look::Wet`, the physics' own closed form),
//! with puddles on soaked roads and the sky's haze in their sheen (`shaders/wet_road.wesl`,
//! `shaders/ground.wesl`). Told (`Told`), never a frame: the wetness when it has moved a
//! step (or bevy's time wrapped), eased in the shaders from what they showed
//! (`wind::Eased`), and the haze now and then while wet, so the chunks' shared materials
//! (`scenery`) are written only then (a material written makes bevy prepare every mesh
//! using it again).

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;

use super::look::Wet;
use crate::wind::Eased;

/// The wetness told moves by this much before it's told again, and how long the shaders
/// take to ease to it (s).
const STEP: f32 = 0.03;
const EASE: f32 = 3.0;
/// While wet, the haze is told again once it has changed this much (a share), at most
/// every `HAZE_EVERY` (s).
const HAZE_STEP: f32 = 0.04;
const HAZE_EVERY: f32 = 2.0;

pub struct WetPlugin;

impl Plugin for WetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Told>()
            .add_systems(PostUpdate, tell.after(crate::grade::apply));
    }
}

/// As the shaders' `Surface` (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct Surface {
    /// The wetness as told (`Eased::to_vec4`).
    pub wet: Vec4,
    /// The sky's haze as the dome draws it (rgb, linear).
    pub sky: Vec4,
}

/// What the wet surfaces were last told; changed (bevy's change detection) only when told
/// again, for `scenery` to write its materials then.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Told {
    pub surface: Surface,
    /// When the haze was last told (s, bevy's time wrapped).
    at: f32,
}

/// The haze the wet surfaces reflect: the dome's, tinted for the time of day.
fn haze(sky: &crate::sky::SkyUniforms) -> Vec3 {
    sky.haze.truncate() * sky.tint.truncate()
}

fn tell(
    time: Res<Time>,
    wet: Res<Wet>,
    dome: Option<Res<crate::sky::SkyMaterial>>,
    domes: Res<Assets<crate::sky::DomeMaterial>>,
    mut told: ResMut<Told>,
) {
    let now = time.elapsed_secs_wrapped();
    let sky = (dome.as_ref())
        .and_then(|dome| domes.get(&dome.0))
        .map_or(crate::sky::SkyUniforms::default(), |m| m.extension.uniforms);
    let sky = haze(&sky);
    let was = told.surface;
    let told_wet = Eased::from_vec4(was.wet);
    let eased = told_wet.after_wrap(now);
    let wrapped = eased != told_wet;
    let fresh = was.wet == Vec4::ZERO && was.sky == Vec4::ZERO;
    let moved = (eased.to - wet.0).abs() >= STEP || (wet.0 == 0.0) != (eased.to == 0.0);
    let shown = eased.to.max(eased.at(now)) > 0.0;
    let old = was.sky.truncate();
    let hazed = shown
        && (now - told.at >= HAZE_EVERY || now < told.at)
        && (sky - old).abs().max_element() > HAZE_STEP * old.max_element().max(0.01);
    if !(fresh || moved || hazed || wrapped) {
        return;
    }
    let wet_now = if fresh {
        Eased::held(wet.0, now)
    } else if moved {
        Eased {
            from: eased.at(now),
            to: wet.0,
            start: now,
            end: now + EASE,
        }
    } else {
        eased
    };
    *told = Told {
        surface: Surface {
            wet: wet_now.to_vec4(),
            sky: sky.extend(1.0),
        },
        at: now,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When bevy's time wraps, the roads stay as wet as told, not back to what they eased
    /// from (dry, on a server with fixed rain).
    #[test]
    fn the_roads_stay_wet_when_the_time_wraps() {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f32(0.1),
            ))
            .insert_resource(Assets::<crate::sky::DomeMaterial>::default())
            .init_resource::<Wet>()
            .init_resource::<Told>()
            .add_systems(PostUpdate, tell);
        let before = app.world().resource::<Time>().wrap_period() - Duration::from_secs(60);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(before);
        app.update();
        app.world_mut().resource_mut::<Wet>().0 = 1.0;
        let mut told = Vec::new();
        for _ in 0..1200 {
            app.update();
            let now = app.world().resource::<Time>().elapsed_secs_wrapped();
            let wet = app.world().resource::<Told>().surface.wet;
            told.push((now, Eased::from_vec4(wet).at(now)));
        }
        assert!(told.iter().any(|&(now, _)| now < 60.0), "wrapped");
        assert!(told[100..].iter().all(|&(_, shown)| shown == 1.0));
    }
}
