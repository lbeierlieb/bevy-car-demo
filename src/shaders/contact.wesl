//! Contact shading (`contact.rs`): a soft darkening where things meet, from the depth the
//! main pass drew alone, in two passes at the render resolution.
//!
//! `occluded` finds how much of the sky each pixel's surface has lost to what stands within
//! `RADIUS` of it (0 none, 1 all), from `TAPS` places round it, turned from pixel to pixel in
//! a pattern of 4 x 4. `shade` takes the mean of 4 x 4 pixels of the same surface, so the
//! pattern goes and nothing of it is left to crawl over the picture as the eye moves, and
//! multiplies the picture with what is left of the light.
//!
//! The depth (reversed, infinite) is `near / distance` and so linear on the screen over any
//! plane: surfaces' normals and "the same surface" both come from its slope.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;
import bevy_render::view::View;

// As bevy's (`mesh_view_types.wesl`); ours is always linear: `be` its start and end (m).
struct Fog {
    base_color: vec4<f32>,
    directional_light_color: vec4<f32>,
    be: vec3<f32>,
    directional_light_exponent: f32,
    bi: vec3<f32>,
    mode: u32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> fog: Fog;
@if(MULTISAMPLED)
@group(0) @binding(2) var depths: texture_depth_multisampled_2d;
@if(!MULTISAMPLED)
@group(0) @binding(2) var depths: texture_depth_2d;
// How much is lost (r) and the depth it was found at (g).
@group(1) @binding(0) var lost: texture_2d<f32>;

/// How far off something still takes light (m).
const RADIUS: f32 = 1.5;
/// The most of the picture's height that may be on the screen.
const WIDEST: f32 = 0.14;
const TAPS: u32 = 12u;
/// The sine of the angle over the surface from which something takes light: the ground's
/// gentle folds don't.
const FLAT: f32 = 0.12;
/// What the taps' mean is multiplied by: the foot of a wall comes to nearly 1.
const GAIN: f32 = 9.0;
/// The most of the light it takes.
const MOST: f32 = 0.5;
/// Nearer than this it fades out (m): the car's cabin stays clean.
const NEAR: vec2<f32> = vec2(0.9, 2.4);
/// And farther off.
const FAR: vec2<f32> = vec2(45.0, 100.0);
/// How far from the plane through a pixel others still are its surface (a share of the depth).
const SAME: f32 = 0.012;

/// The depth there, of the pixel's first sample.
fn depth_at(pixel: vec2<i32>) -> f32 {
    let last = vec2<i32>(textureDimensions(depths)) - 1;
    return textureLoad(depths, clamp(pixel, vec2(0), last), 0);
}

/// The smaller of the two slopes to a pixel's neighbours: the one on its own surface.
fn slope(before: f32, here: f32, after: f32) -> f32 {
    let a = here - before;
    let b = after - here;
    return select(b, a, abs(a) < abs(b));
}

@fragment
fn occluded(in: FullscreenVertexOutput) -> @location(0) vec2<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = depth_at(pixel);
    let near = view.clip_from_view[3][2];
    let distance = near / max(depth, 1e-9);
    if (distance > FAR.y || distance < NEAR.x) {
        return vec2(0.0, depth);
    }
    let size = view.viewport.zw;
    let lens = vec2(view.clip_from_view[0][0], view.clip_from_view[1][1]);
    // From a pixel to the view ray through it, at distance 1.
    let per_pixel = vec2(2.0, -2.0) / (size * lens);
    let ray = (in.position.xy - 0.5 * size) * per_pixel;
    let here = vec3(ray, -1.0) * distance;

    let across = slope(depth_at(pixel - vec2(1, 0)), depth, depth_at(pixel + vec2(1, 0))) / per_pixel.x;
    let down = slope(depth_at(pixel - vec2(0, 1)), depth, depth_at(pixel + vec2(0, 1))) / per_pixel.y;
    let normal = normalize(vec3(-across, -down, depth - ray.x * across - ray.y * down));

    let metre = 1.0 / (abs(per_pixel.y) * distance);
    let reach = min(RADIUS * metre, WIDEST * size.y);
    let radius = reach / metre;

    // 16 different turns, neighbours far apart (a Bayer matrix).
    let x = u32(pixel.x) & 3u;
    let y = u32(pixel.y) & 3u;
    let z = x ^ y;
    let turn = f32(((z & 1u) << 3u) | ((y & 1u) << 2u) | (z & 2u) | (y >> 1u)) / 16.0;
    let start = fract(turn * 5.0);

    var sum = 0.0;
    for (var i = 0u; i < TAPS; i++) {
        let far = reach * (f32(i) + 0.25 + 0.75 * start) / f32(TAPS);
        let angle = (f32(i) * 0.38196601 + turn) * 6.2831853;
        let at = in.position.xy + far * vec2(cos(angle), sin(angle));
        let tap = vec2<i32>(floor(at));
        let there = depth_at(tap);
        let tap_ray = (vec2<f32>(tap) + 0.5 - 0.5 * size) * per_pixel;
        let to = vec3(tap_ray, -1.0) * (near / max(there, 1e-9)) - here;
        let square = dot(to, to) + 1e-6;
        let up = dot(to, normal) * inverseSqrt(square);
        sum += max(up - FLAT, 0.0) * saturate(1.0 - square / (radius * radius));
    }
    return vec2(saturate(sum * GAIN / f32(TAPS)), depth);
}

@fragment
fn shade(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let last = vec2<i32>(textureDimensions(lost)) - 1;
    let here = textureLoad(lost, pixel, 0).g;
    let near = view.clip_from_view[3][2];
    // A pixel on an edge has other surfaces' samples too: each takes its own surface's.
    @if(MULTISAMPLED)
    let samples = vec4(
        textureLoad(depths, pixel, 0),
        textureLoad(depths, pixel, 1),
        textureLoad(depths, pixel, 2),
        textureLoad(depths, pixel, 3),
    );
    @if(!MULTISAMPLED)
    let samples = vec4(here);
    if (near / max(max(samples.x, samples.y), max(samples.z, samples.w)) > FAR.y) {
        return vec4(1.0);
    }

    let across = slope(
        textureLoad(lost, max(pixel - vec2(1, 0), vec2(0)), 0).g,
        here,
        textureLoad(lost, min(pixel + vec2(1, 0), last), 0).g,
    );
    let down = slope(
        textureLoad(lost, max(pixel - vec2(0, 1), vec2(0)), 0).g,
        here,
        textureLoad(lost, min(pixel + vec2(0, 1), last), 0).g,
    );
    var sum = vec4(0.0);
    var weights = vec4(1e-4);
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let there = textureLoad(lost, clamp(pixel + vec2(x, y), vec2(0), last), 0).rg;
            let off = abs(there.g - f32(x) * across - f32(y) * down - samples);
            let weight = saturate(2.0 - off / (SAME * samples + 1e-9));
            sum += there.r * weight;
            weights += weight;
        }
    }
    let far = near / max(samples, vec4(1e-9));
    let clear = saturate((fog.be.y - far) / (fog.be.y - fog.be.x));
    let shown = smoothstep(vec4(NEAR.x), vec4(NEAR.y), far)
        * (1.0 - smoothstep(vec4(FAR.x), vec4(FAR.y), far)) * clear * clear;
    let light = 1.0 - MOST * sum / weights * shown;
    return vec4(vec3(dot(light, vec4(0.25))), 1.0);
}
