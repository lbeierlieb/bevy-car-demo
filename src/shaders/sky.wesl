//! The sky dome (`sky::SkyMaterial`): the texture holds the clear sky's colour (rgb) and
//! the clouds' noise (a); the clouds are shaded here from the weather's uniform, so the
//! cover changes without a new texture. Unlit and unfogged; `tint` is the time of day's.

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
    // Towards the sun (xyz, normalised).
    sun: vec4<f32>,
}

@group(3) @binding(100) var<uniform> sky: Sky;

// The clouds' sunlit tops, their shaded undersides and the sun's glow (linear).
const CLOUD_LIT: vec3<f32> = vec3(1.0, 0.9777, 0.9131);
const CLOUD_SHADE: vec3<f32> = vec3(0.3916, 0.4621, 0.6038);
const GLOW: vec3<f32> = vec3(1.0, 0.8550, 0.5711);

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let texel = pbr_input.material.base_color;
    let d = normalize(in.world_position.xyz - view.world_position.xyz);
    let up = max(d.y, 0.0);
    let toward = max(dot(d, sky.sun.xyz), 0.0);
    let haze = sky.haze.rgb;
    // Clouded over, the blue and the sun's glow go into a grey a little brighter
    // overhead.
    let grey = haze * (1.0 + 0.12 * up);
    var color = mix(texel.rgb, grey, sky.haze.a);

    // The clouds, from the noise: dense where it's over the start, thick (shaded
    // underneath) further over.
    let start = sky.clouds.x;
    let n = texel.a;
    let density = smoothstep(start, start + 0.16, n);
    let thick = smoothstep(start + 0.06, start + 0.32, n);
    var cloud = mix(CLOUD_LIT, CLOUD_SHADE, thick * 0.8);
    cloud += GLOW * (1.0 - thick) * 0.5 * pow(toward, 10.0) * sky.clouds.z;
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
