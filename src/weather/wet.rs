//! Wet surfaces (cosmetic, local): the roads, their markings and the ground go darker and
//! glossier with the roads' wetness as shown (`look::Wet`, the physics' own closed form),
//! with puddles on soaked roads and the sky's haze in their sheen (`shaders/wet_road.wesl`,
//! `shaders/ground.wesl`). Told (`Told`), never a frame: the wetness when it has moved a
//! step, eased in the shaders from what they showed (`wind::Eased`), and the haze now and
//! then while wet, so the chunks' shared materials (`scenery`) are written only then (a
//! material written makes bevy prepare every mesh using it again).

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
    let eased = Eased {
        from: was.wet.x,
        to: was.wet.y,
        start: was.wet.z,
        end: was.wet.w,
    };
    let fresh = was.wet == Vec4::ZERO && was.sky == Vec4::ZERO;
    let moved = (eased.to - wet.0).abs() >= STEP || (wet.0 == 0.0) != (eased.to == 0.0);
    let shown = eased.to.max(eased.at(now)) > 0.0;
    let old = was.sky.truncate();
    let hazed = shown
        && (now - told.at >= HAZE_EVERY || now < told.at)
        && (sky - old).abs().max_element() > HAZE_STEP * old.max_element().max(0.01);
    if !(fresh || moved || hazed) {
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
