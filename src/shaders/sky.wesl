//! The sky dome (`sky::SkyMaterial`): the texture holds the clear sky's colour (rgb) and
//! the clouds' noise (a); the sun and the moon with their glow, and the clouds, are drawn
//! here from the uniform, so the time of day and the cover change without a new texture.
//! Unlit and unfogged; `tint` is the time of day's.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
    mesh_view_bindings::view,
};

struct Sky {
    // The time of day's tint (rgb).
    tint: vec4<f32>,
    // The haze at the horizon as the weather makes it (rgb, linear); how grey the
    // clear sky has gone (a).
    haze: vec4<f32>,
    // The noise level the clouds start at (x), how dark they are (y), how much the sun
    // lights their edges (z), how much fog hides the sky (w).
    clouds: vec4<f32>,
    // Towards the sun (xyz, normalised), how bright its disc is (w).
    sun: vec4<f32>,
    // The sun's glow over the sky (rgb), how strong its halo is (a).
    glow: vec4<f32>,
    // Towards the moon (xyz, normalised), how much it shows (w).
    moon: vec4<f32>,
}

@group(3) @binding(100) var<uniform> sky: Sky;

// The clouds' sunlit tops, their shaded undersides and the high sun's and the moon's glow
// (linear).
const CLOUD_LIT: vec3<f32> = vec3(1.0, 0.9777, 0.9131);
const CLOUD_SHADE: vec3<f32> = vec3(0.3916, 0.4621, 0.6038);
const GLOW: vec3<f32> = vec3(1.0, 0.8550, 0.5711);

// The discs' radii: the sun's high up and at the horizon, the moon's (radians).
const SUN_HIGH: f32 = 0.0096;
const SUN_LOW: f32 = 0.0157;
const MOON: f32 = 0.0096;
// The low sun's disc.
const SUN_RED: vec3<f32> = vec3(1.0, 0.62, 0.28);

// A disc of that radius, its rim a little soft, by how far (radians) from its middle.
fn disc(away: f32, radius: f32) -> f32 {
    return 1.0 - smoothstep(0.88 * radius, radius, away);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let texel = pbr_input.material.base_color;
    let d = normalize(in.world_position.xyz - view.world_position.xyz);
    let up = max(d.y, 0.0);
    let toward = max(dot(d, sky.sun.xyz), 0.0);
    let to_moon = max(dot(d, sky.moon.xyz), 0.0);
    let haze = sky.haze.rgb;
    // Clouded over, the blue and the sun's glow go into a grey a little brighter
    // overhead.
    let grey = haze * (1.0 + 0.12 * up);
    var color = texel.rgb;
    // The sun: a broad glow (as the fog's, `grade::apply`), a tighter halo and the disc,
    // which grows a little and reddens near the horizon and goes under it.
    let height = smoothstep(0.02, 0.4, sky.sun.y);
    let warmth = sky.glow.rgb / max(max(sky.glow.r, sky.glow.g), max(sky.glow.b, 1e-4));
    color += sky.glow.rgb * pow(toward, 6.0);
    color += warmth * sky.glow.a * pow(toward, mix(90.0, 120.0, height));
    color = mix(
        color,
        mix(SUN_RED, vec3(1.0), height) * sky.sun.w,
        disc(length(d - sky.sun.xyz), mix(SUN_LOW, SUN_HIGH, height))
            * smoothstep(-0.004, 0.002, d.y),
    );
    // The moon, paler by the tint.
    color += GLOW * (0.18 * pow(to_moon, 6.0) + 0.35 * pow(to_moon, 120.0)) * sky.moon.w;
    color = mix(color, vec3(1.0), disc(length(d - sky.moon.xyz), MOON) * sky.moon.w);
    color = mix(color, grey, sky.haze.a);

    // The clouds, from the noise: dense where it's over the start, thick (shaded
    // underneath) further over.
    let start = sky.clouds.x;
    let n = texel.a;
    let density = smoothstep(start, start + 0.16, n);
    let thick = smoothstep(start + 0.06, start + 0.32, n);
    var cloud = mix(CLOUD_LIT, CLOUD_SHADE, thick * 0.8);
    let edges = min(2.8 * sky.glow.rgb, vec3(0.7)) * pow(toward, 10.0)
        + GLOW * 0.5 * pow(to_moon, 10.0) * sky.moon.w;
    cloud += edges * (1.0 - thick) * sky.clouds.z;
    // Rain clouds: grey, darker than the sky between them, the thick parts most.
    cloud = mix(cloud, haze * (0.72 - 0.34 * thick), sky.clouds.y);
    // Far clouds take on the haze.
    cloud = mix(haze, cloud, smoothstep(0.0, 0.35, up));
    color = mix(color, cloud, density * 0.95 * smoothstep(0.02, 0.12, up));
    // Fog hides the sky.
    color = mix(color, haze, sky.clouds.w);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4(color * sky.tint.rgb, 1.0));
    return out;
}
