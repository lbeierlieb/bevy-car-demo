//! The cars' material (`visuals::CarMaterial`): the standard material, darker and
//! glossier where the car is wet: in the rain all over, after wading up to the water's
//! line in the mesh's own frame (the body's: metres over the ground), with a ragged edge
//! of drops over it.
//! Dry (wetness 0) it's the standard material as it is, but for the glass: the faces
//! whose vertex colour's alpha is under 0.75 (`body::model`'s `GLASS_ALPHA`) are drawn
//! smooth as glass (a small, sharp highlight of the sun and the lamps) and mirror the
//! sky by Fresnel (the fog's colour, the haze at the horizon: faint face on, strong at a
//! grazing angle; the ground's darker below the horizon), where the paint keeps its
//! broad sheen.
//!
//! With `CAR_REFLECTIONS` (a body's material while `Graphics::car_reflections` is on) the glass
//! mirrors `surroundings` instead, and so does the paint (alpha 1; what's matt has
//! `body::MATT_ALPHA`), like a clear coat. They are calculated: the sky's gradient, brightest
//! over the horizon, with the light's glow, a dark line of trees and the land lit as the land
//! is, or a room. All they follow is in the view already (the fog's colour, the lights), so nothing is told for the
//! time of day.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_functions::get_local_from_world,
    mesh_view_bindings,
    mesh_view_bindings::view,
    pbr_types::PbrInput,
};

// The glass's roughness (bevy's least is 0.089): a highlight a few pixels across.
const GLASS_ROUGHNESS: f32 = 0.15;
// How much of the sky the glass mirrors at most (at a grazing angle), so it never goes
// white all over.
const GLASS_MIRROR: f32 = 0.85;
// The ground's share of the sky's colour where the glass mirrors what's below the horizon.
const GLASS_GROUND: f32 = 0.3;

// The glass's mirroring face on with the surroundings (without, glass's own 4 %).
const GLASS_FACING: f32 = 0.16;

// How much of the surroundings the paint mirrors: face on, what a grazing angle adds, and
// what being wet adds to both (shares); and how much of it in a room.
const PAINT_FACING: f32 = 0.28;
const PAINT_GRAZING: f32 = 0.45;
const PAINT_WET: vec2<f32> = vec2(0.03, 0.1);
const PAINT_ROOM: f32 = 0.35;
// How much of the mirrored colours' hue the paint leaves out, so it keeps its own.
const PAINT_GREYS: f32 = 0.7;
// The share of the light's glow over the sky in it: all of a low sun's turned black white.
const PAINT_GLOW: f32 = 0.2;
// The paint of cars further off mirrors nothing (m, fading out from the first).
const PAINT_FAR: vec2<f32> = vec2(90.0, 130.0);
// The sky straight up against the haze's colour (`sky::ZENITH` over `sky::HAZE`, a third of
// it fair weather's clouds: the bare blue made black cars navy), the haze where there's no
// fog, and how fast the one goes into the other (as `sky::sky`).
const ZENITH: vec3<f32> = vec3(0.58, 0.57, 0.82);
const HAZE: vec3<f32> = vec3(0.507, 0.658, 0.827);
const THINS: f32 = 3.2;
// A clear sky is mirrored brightest right over the trees (x, times its colour) and darker
// upwards (y, how fast z), so the horizon stands out and a roof isn't grey all over.
const BAND: vec3<f32> = vec3(3.0, 0.45, 4.5);
// A grey sky likewise, much less (or black cars go grey in the rain).
const BAND_GREY: vec2<f32> = vec2(0.85, 0.4);
// The high sun's and the moon's glow over the sky, a share of their light.
const GLOW: f32 = 0.03;
// What the land, a road and the trees throw back of the light on them.
const LAND: vec3<f32> = vec3(0.045, 0.05, 0.028);
const ROAD: vec3<f32> = vec3(0.04, 0.04, 0.04);
const TREES: vec3<f32> = vec3(0.015, 0.02, 0.01);
// How far off the trees stand (m), how wide their crowns' waves are (m) and between which
// heights their tops go (the ray's rise).
const TREES_AWAY: f32 = 45.0;
const TREES_WAVE: f32 = 10.0;
const TREES_UP: vec2<f32> = vec2(0.05, 0.28);
// How soft the horizon and the trees' tops are at least (the ray's rise either way), and
// what a grey sky adds.
const EDGE: f32 = 0.015;
const EDGE_GREY: f32 = 0.03;
// A shop's room: its floor, walls and ceiling, and its lamps.
const FLOOR: vec3<f32> = vec3(0.10, 0.10, 0.10);
const WALLS: vec3<f32> = vec3(0.30, 0.31, 0.32);
const CEILING: vec3<f32> = vec3(0.50, 0.51, 0.52);
const LAMPS: vec3<f32> = vec3(1.1, 1.1, 1.05);

struct Wet {
    // How wet (x, 0..1), up to where (y, m in the mesh's frame; very high: all of it), how
    // wet over that (z, by the rain). What's mirrored: how grey the sky is (w, 0..1), a
    // room (below 0).
    look: vec4<f32>,
}

@group(3) @binding(100) var<uniform> wet: Wet;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var glass = false;
    var paint = false;
    @if(VERTEX_COLORS) {
        glass = in.color.a < 0.75;
        paint = in.color.a > 0.95;
        // The marker's alpha out again: the material's own (a ghost's) is left.
        let base = pbr_input.material.base_color;
        pbr_input.material.base_color = vec4(base.rgb, base.a / in.color.a);
    }
    var soaked = 0.0;
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let wetness = wet.look.x;
    if wetness > 0.0 {
        let local = (get_local_from_world(in.instance_index) * vec4(in.world_position.xyz, 1.0)).xyz;
        // The line wavers along the car, with drops splashed over it.
        let along = local.z * 6.0 + local.x * 3.0;
        let line = wet.look.y + 0.03 * (noise(vec2(along, 0.5)) - 0.5);
        let drops = step(0.78, noise(local.zy * vec2(28.0, 40.0) + local.x * 13.0))
            * (1.0 - smoothstep(line, line + 0.12, local.y));
        let below = 1.0 - smoothstep(line - 0.04, line + 0.01, local.y);
        let w = max(wetness * max(below, 0.7 * drops), wet.look.z);
        soaked = w;
        let base = pbr_input.material.base_color;
        pbr_input.material.base_color = vec4(base.rgb * (1.0 - 0.4 * w), base.a);
        pbr_input.material.perceptual_roughness = mix(
            pbr_input.material.perceptual_roughness,
            0.15,
            0.75 * w,
        );
    }
    if glass {
        pbr_input.material.perceptual_roughness = GLASS_ROUGHNESS;
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    var blur = 0.0;
    @if(CAR_REFLECTIONS) {
        // How far the mirrored ray rises from one pixel to the next: edges no sharper.
        blur = fwidth(reflect(-pbr_input.V, pbr_input.N).y);
    }
    if glass {
        out.color = vec4(mirrored(pbr_input, out.color.rgb, blur), out.color.a);
    }
    @if(CAR_REFLECTIONS) {
        if paint {
            out.color = vec4(coated(pbr_input, out.color.rgb, soaked, blur), out.color.a);
        }
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}

// The glass's colour lit (`lit`) with the sky mirrored over it by Fresnel (Schlick's,
// glass's 4 % face on).
fn mirrored(pbr_input: PbrInput, lit: vec3<f32>, blur: f32) -> vec3<f32> {
    let r = reflect(-pbr_input.V, pbr_input.N);
    @if(CAR_REFLECTIONS) {
        let fresnel = GLASS_FACING + (1.0 - GLASS_FACING) * grazing(pbr_input);
        let seen = surroundings(pbr_input.world_position.xyz, r, blur, 1.0);
        return mix(lit, seen, GLASS_MIRROR * fresnel);
    }
    @if(!CAR_REFLECTIONS) {
        let fresnel = 0.04 + 0.96 * grazing(pbr_input);
        var sky = vec3(0.0);
        @if(DISTANCE_FOG) {
            sky = mesh_view_bindings::fog.base_color.rgb;
        }
        let seen = sky * mix(GLASS_GROUND, 1.0, smoothstep(-0.15, 0.05, r.y));
        return mix(lit, seen, GLASS_MIRROR * fresnel);
    }
}

// Schlick's: 0 face on, 1 at a grazing angle.
fn grazing(pbr_input: PbrInput) -> f32 {
    let k = 1.0 - clamp(dot(pbr_input.N, pbr_input.V), 0.0, 1.0);
    return k * k * k * k * k;
}

// The paint's colour lit (`lit`) with what its clear coat mirrors over it: the bright sky
// shows on dark paint, the dark land on light paint.
@if(CAR_REFLECTIONS)
fn coated(pbr_input: PbrInput, lit: vec3<f32>, soaked: f32, blur: f32) -> vec3<f32> {
    let at = pbr_input.world_position.xyz;
    let near = 1.0 - smoothstep(PAINT_FAR.x, PAINT_FAR.y, distance(view.world_position, at));
    if near <= 0.0 {
        return lit;
    }
    let shares = vec2(PAINT_FACING, PAINT_GRAZING) + PAINT_WET * soaked;
    let k = 1.0 - clamp(dot(pbr_input.N, pbr_input.V), 0.0, 1.0);
    let room = select(1.0, PAINT_ROOM, wet.look.w < 0.0);
    // (Wider than Schlick's: a bonnet seen from behind the car is to mirror too.)
    let share = (shares.x + shares.y * k * k * k) * near * room;
    let seen = surroundings(at, reflect(-pbr_input.V, pbr_input.N), blur, PAINT_GLOW);
    let grey = vec3(dot(seen, vec3(0.2126, 0.7152, 0.0722)));
    return mix(lit, mix(seen, grey, PAINT_GREYS), share);
}

// What's seen from `at` along `r` (one long), its edges at least `blur` soft, with
// this share of the light's glow.
@if(CAR_REFLECTIONS)
fn surroundings(at: vec3<f32>, r: vec3<f32>, blur: f32, glows: f32) -> vec3<f32> {
    if wet.look.w < 0.0 {
        let room = mix(WALLS, CEILING, smoothstep(0.35, 0.6, r.y));
        let lamps = smoothstep(0.62, 0.7, r.y) * (1.0 - smoothstep(0.8, 0.88, r.y));
        return mix(FLOOR, mix(room, LAMPS, 0.6 * lamps), smoothstep(-0.2, -0.05, r.y));
    }
    var haze = HAZE;
    @if(DISTANCE_FOG) {
        haze = mesh_view_bindings::fog.base_color.rgb;
    }
    // The trees go past as the car drives: their tops' heights are places on the map.
    let there = at.xz + normalize(r.xz + vec2(1e-4, 0.0)) * TREES_AWAY;
    let tops = mix(TREES_UP.x, TREES_UP.y, noise(there / TREES_WAVE));
    let up = max(r.y, 0.0);
    let band = exp(-BAND.z * max(up - tops, 0.0));
    var sky = mix(
        haze * mix(ZENITH, vec3(1.0), exp(-THINS * up)) * mix(BAND.y, BAND.x, band),
        haze * mix(BAND_GREY.y, BAND_GREY.x, band),
        wet.look.w,
    );
    // The light on the land, and its glow over the sky.
    var light = mesh_view_bindings::lights.ambient_color.rgb * view.exposure;
    if mesh_view_bindings::lights.n_directional_lights > 0u {
        let sun = mesh_view_bindings::lights.directional_lights[0].direction_to_light;
        let sunlight = mesh_view_bindings::lights.directional_lights[0].color.rgb * view.exposure;
        var glow = vec3(GLOW);
        @if(DISTANCE_FOG) {
            // (A low sun's, as the fog's: `grade::apply`.)
            let low = mesh_view_bindings::fog.directional_light_color;
            glow += low.rgb * low.a;
        }
        let toward = max(dot(r, sun), 0.0);
        let toward2 = toward * toward;
        sky += sunlight * glows * glow * toward2 * toward2 * toward2;
        light += sunlight * max(sun.y, 0.0) / 3.14159;
    }
    // Open land, the road the car's on right below, both into the haze far off.
    let land = light * mix(LAND, ROAD, smoothstep(0.25, 0.6, -r.y));
    let below = mix(land, haze, 0.1 * exp(min(r.y, 0.0) * 14.0));
    let edge = max(EDGE + EDGE_GREY * wet.look.w, blur);
    let trees = mix(light * TREES, haze, 0.04);
    let above = mix(trees, sky, smoothstep(tops - edge, tops + edge, r.y));
    return mix(below, above, smoothstep(-2.0 * edge, 0.0, r.y));
}
