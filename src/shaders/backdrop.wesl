//! The window's picture (`backdrop.rs`): egui's menus (premultiplied, at the window's
//! size) over the 3D view, scaled up bilinearly from the render resolution.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;
@group(0) @binding(2) var menus: texture_2d<f32>;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let under = textureSample(scene, scene_sampler, in.uv).rgb;
    let over = textureLoad(menus, vec2<i32>(in.position.xy), 0);
    return vec4(over.rgb + (1.0 - over.a) * under, 1.0);
}
