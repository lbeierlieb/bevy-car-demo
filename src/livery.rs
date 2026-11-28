//! What makes a police car (`Looks::police`) look like one: a light bar on the roof
//! flashing blue, and a blue band along each side with "POLICE" on it. Made up, no real
//! force's colours or crest. Local and cosmetic: the server only says it's a police car;
//! the flashing is each game's own (every police car in step), brighter as it gets dark
//! (`grade::Darkness`). `visuals` puts the parts on the car's body (`Livery::parts`).

use std::collections::HashMap;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::body::Body;
use crate::grade::Darkness;
use crate::looks::Looks;

/// The band's colour (sRGB) and how tall it is (m).
const BAND: [u8; 3] = [18, 48, 150];
const BAND_HEIGHT: f32 = 0.17;
/// The band's texture, its lettering's height in it (px) and how far its letters spread.
const TEXTURE: (usize, usize) = (768, 64);
const LETTERS: f32 = 52.0;
const SPREAD: f32 = 6.0;
const WORD: &str = "POLICE";
/// The lenses' glow when lit (emissive, linear), by day and how much more at full dark.
const LIT: LinearRgba = LinearRgba::rgb(0.4, 1.4, 14.0);
const DARK_BOOST: f32 = 3.0;
/// The flashing: each side flashes twice in turn, a cycle this long (s), each flash
/// this long.
const CYCLE: f32 = 0.9;
const FLASH: f32 = 0.08;

pub struct LiveryPlugin;

impl Plugin for LiveryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(PostUpdate, flash);
    }
}

/// The light bar's and the band's materials, a cube for the bar's pieces, and each
/// chassis' bands.
#[derive(Resource)]
pub struct Livery {
    cube: Handle<Mesh>,
    bar: Handle<StandardMaterial>,
    /// Left and right.
    lenses: [Handle<StandardMaterial>; 2],
    band: Handle<StandardMaterial>,
    bands: HashMap<(u64, usize), Handle<Mesh>>,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let lens = |materials: &mut Assets<StandardMaterial>| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.08, 0.14, 0.45),
            perceptual_roughness: 0.2,
            ..default()
        })
    };
    commands.insert_resource(Livery {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        bar: materials.add(StandardMaterial {
            base_color: Color::srgb(0.08, 0.08, 0.09),
            perceptual_roughness: 0.5,
            ..default()
        }),
        lenses: [lens(&mut materials), lens(&mut materials)],
        band: materials.add(StandardMaterial {
            base_color_texture: Some(images.add(band_image())),
            perceptual_roughness: 0.45,
            cull_mode: None,
            ..default()
        }),
        bands: HashMap::new(),
    });
}

impl Livery {
    /// A police car's parts, in its body's design frame (children of the body): mesh,
    /// material and where.
    pub fn parts(
        &mut self,
        looks: &Looks,
        meshes: &mut Assets<Mesh>,
    ) -> Vec<(Handle<Mesh>, Handle<StandardMaterial>, Transform)> {
        let build = &looks.build;
        let chassis = build.chassis();
        let wheels = chassis.wheels();
        let body = &chassis.body;
        let band = (self.bands)
            .entry((build.catalogue.fingerprint(), build.chassis))
            .or_insert_with(|| meshes.add(bands(body, &wheels)))
            .clone();
        let mut parts = vec![(band, self.band.clone(), Transform::IDENTITY)];
        // The light bar across the middle of the roof (over the deck on an open car).
        let top = body.height();
        let flat: Vec<f32> = (body.cabin.iter())
            .filter(|p| p[1] > top - 0.03)
            .map(|p| p[0])
            .collect();
        let x = if flat.is_empty() {
            body.length / 2.0
        } else {
            flat.iter().sum::<f32>() / flat.len() as f32
        };
        let half = body.tumblehome * body.cabin_half_width(x);
        let z = body.z(x, &wheels);
        let piece = |at: Vec3, size: Vec3| Transform::from_translation(at).with_scale(size);
        parts.push((
            self.cube.clone(),
            self.bar.clone(),
            piece(
                Vec3::new(0.0, top + 0.04, z),
                Vec3::new(1.6 * half, 0.05, 0.24),
            ),
        ));
        for (side, lens) in [-1.0, 1.0].into_iter().zip(&self.lenses) {
            parts.push((
                self.cube.clone(),
                lens.clone(),
                piece(
                    Vec3::new(side * 0.42 * half, top + 0.1, z),
                    Vec3::new(0.76 * half, 0.075, 0.2),
                ),
            ));
        }
        parts
    }
}

/// The bands along both sides, a little proud of the body, the word
/// reading from the back to the front on the right and from the front to the back on
/// the left (as it does seen from either side).
fn bands(body: &Body, wheels: &crate::body::Wheels) -> Mesh {
    // Between the wheel arches, midway up the side between the bumpers' top and the
    // shoulder (the side's strip runs along the bumpers' top).
    let from = body.front_overhang + wheels.radius[0] + 0.2;
    let to = body.front_overhang + wheels.wheelbase - wheels.radius[1] - 0.2;
    let middle = (body.bumper_top + body.deck_height((from + to) / 2.0) - 0.05) / 2.0 + 0.02;
    let (bottom, top) = (middle - BAND_HEIGHT / 2.0, middle + BAND_HEIGHT / 2.0);
    const STEPS: usize = 8;
    let (mut positions, mut normals, mut uvs, mut indices) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for side in [-1.0f32, 1.0] {
        let first = positions.len() as u32;
        for i in 0..=STEPS {
            let t = i as f32 / STEPS as f32;
            let x = from + (to - from) * t;
            let across = side * (body.half_width(x) + 0.006);
            let z = body.z(x, wheels);
            // The right side reads towards the front (smaller x), the left the other way.
            let u = if side > 0.0 { 1.0 - t } else { t };
            for (y, v) in [(top, 0.0), (bottom, 1.0)] {
                positions.push([across, y, z]);
                normals.push([side, 0.0, 0.0]);
                uvs.push([u, v]);
            }
        }
        for i in 0..STEPS as u32 {
            let a = first + 2 * i;
            indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// The band's texture: blue, the word in white in the middle, its letters spread out.
fn band_image() -> Image {
    let font = FontRef::try_from_slice(include_bytes!("../assets/fonts/Ubuntu-M.ttf"))
        .expect("the font is a font");
    let scale = PxScale::from(LETTERS * 1.4);
    let scaled = font.as_scaled(scale);
    let (width, height) = TEXTURE;
    let advance: f32 = WORD
        .chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum::<f32>()
        + SPREAD * (WORD.len() - 1) as f32;
    let mut x = (width as f32 - advance) / 2.0;
    let baseline = (height as f32 + scaled.ascent() * 0.72) / 2.0;
    let mut cover = vec![0.0f32; width * height];
    for c in WORD.chars() {
        let id = scaled.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, point(x, baseline));
        x += scaled.h_advance(id) + SPREAD;
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, c| {
            let px = bounds.min.x as i32 + gx as i32;
            let py = bounds.min.y as i32 + gy as i32;
            if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                let i = py as usize * width + px as usize;
                cover[i] = cover[i].max(c);
            }
        });
    }
    let mut data = Vec::with_capacity(width * height * 4);
    for c in cover {
        for (i, &blue) in BAND.iter().enumerate() {
            let white = [245.0, 245.0, 245.0][i];
            data.push((blue as f32 + (white - blue as f32) * c).round() as u8);
        }
        data.push(255);
    }
    Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Whether the left and the right lenses are lit at `t` (s): each side twice in turn.
fn lit(t: f32) -> [bool; 2] {
    let phase = t.rem_euclid(CYCLE) / CYCLE * 4.0;
    let flash = |from: f32| (from..from + FLASH / CYCLE * 4.0).contains(&phase);
    let left = flash(0.0) || flash(0.8);
    let right = flash(2.0) || flash(2.8);
    [left, right]
}

/// The lenses flash.
fn flash(
    time: Res<Time>,
    darkness: Option<Res<Darkness>>,
    livery: Option<Res<Livery>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<[bool; 2]>,
    mut last_dark: Local<f32>,
) {
    let Some(livery) = livery else {
        return;
    };
    let on = lit(time.elapsed_secs());
    let dark = darkness.map_or(0.0, |d| d.0);
    if on == *last && (dark - *last_dark).abs() < 0.01 {
        return;
    }
    *last = on;
    *last_dark = dark;
    for (lens, on) in livery.lenses.iter().zip(on) {
        if let Some(mut material) = materials.get_mut(lens) {
            material.emissive = if on {
                LIT * (1.0 + DARK_BOOST * dark)
            } else {
                LinearRgba::BLACK
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two sides take turns, each flashing twice a cycle.
    #[test]
    fn the_lenses_flash_in_turn() {
        let samples: Vec<[bool; 2]> = (0..900).map(|i| lit(i as f32 * 0.001)).collect();
        assert!(samples.iter().all(|&[l, r]| !(l && r)), "never both");
        let flashes = |side: usize| {
            (samples.windows(2))
                .filter(|w| !w[0][side] && w[1][side])
                .count()
                + usize::from(samples[0][side])
        };
        assert_eq!((flashes(0), flashes(1)), (2, 2));
    }
}
