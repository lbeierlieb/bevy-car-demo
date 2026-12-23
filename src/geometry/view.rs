//! Drawing solids: a car's bay with what's taken in it, and what hits what, for the shops and the
//! catalogue viewer.

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;

use super::{Point, Solid};
use crate::body::Builder;
use crate::catalogue::Catalogue;
use crate::items::{Item, Kind, Panel};

/// How thick a wall is drawn (m).
const THIN: f32 = 0.004;
/// How many sides a round solid is drawn with.
const SIDES: usize = 16;

/// `solids` as one mesh in `color`, lighter above and darker below, so their shape shows without
/// any light too (`through`).
pub fn mesh<'a>(solids: impl IntoIterator<Item = &'a Solid>, color: [f32; 3]) -> Mesh {
    let mut b = Builder::default();
    for solid in solids {
        draw(&mut b, solid, color);
    }
    let mut mesh = b.build();
    let shades: Option<Vec<f32>> = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .and_then(|normals| normals.as_float3())
        .map(|normals| {
            let light = Vec3::new(-0.36, 0.86, -0.36);
            (normals.iter())
                .map(|&normal| 0.7 + 0.3 * light.dot(normal.into()))
                .collect()
        });
    if let (Some(shades), Some(VertexAttributeValues::Float32x4(colors))) =
        (shades, mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR))
    {
        for (color, shade) in colors.iter_mut().zip(shades) {
            color[..3].iter_mut().for_each(|part| *part *= shade);
        }
    }
    mesh
}

/// `solids` as one mesh of cast iron, lit as anything else on a car.
pub(crate) fn solid_mesh(solids: &[Solid]) -> Mesh {
    let mut b = Builder::default();
    for solid in solids {
        draw(&mut b, solid, [0.42, 0.43, 0.45]);
    }
    b.build()
}

/// `solid` into `b`: as it is, a wall as a thin sheet at its face.
pub(crate) fn draw(b: &mut Builder, solid: &Solid, color: [f32; 3]) {
    match solid {
        Solid::Box { pose, size } => {
            b.oriented_box(pose.at, super::columns(&pose.axes), *size, color);
        }
        Solid::Cylinder { from, to, radius } => b.cylinder(*from, *to, *radius, SIDES, color),
        // (Its staves: it's seen from inside too.)
        Solid::Ring { .. } => {
            for stave in solid.pieces() {
                b.oriented_box(stave.centre, stave.axes, 2.0 * stave.half, color);
            }
        }
        Solid::Tube { path, radius } => {
            for pair in path.windows(2) {
                b.cylinder(pair[0], pair[1], *radius, SIDES, color);
            }
        }
        Solid::Wall { pose, size } => {
            let at = pose.at - pose.axes.x_axis * (THIN / 2.0);
            let size = Vec3::new(THIN, size[1], size[0]);
            b.oriented_box(at, super::columns(&pose.axes), size, color);
        }
    }
}

/// A see-through colour that shows through whatever is in front of it: what hits what is mostly
/// inside.
pub fn through(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        // (In steps of the depth buffer: through whatever is further off than a fifth of the way.)
        depth_bias: 3e7,
        ..default()
    }
}

/// What's in the way of what (`through`).
pub const RED: Color = Color::srgba(1.0, 0.1, 0.06, 0.55);

/// How a tube runs (`through`).
pub const ROUTE: Color = Color::srgba(1.0, 0.72, 0.1, 0.5);

/// What's being made of tube (`through`).
pub const MADE: Color = Color::srgba(0.35, 0.8, 1.0, 0.6);

/// `car` as it's shown with something to see in its bay: without the lids over it.
pub fn opened(catalogue: &Catalogue, car: &Item) -> Item {
    let mut car = car.clone();
    let slots = &car.def(catalogue).slots;
    for (slot, item) in slots.iter().zip(&mut car.slots) {
        if matches!(slot.kind, Kind::Body(Panel::Bonnet | Panel::Hatch)) {
            *item = None;
        }
    }
    car
}

/// A room that's taken, seen through: a shell's walls (`WALL`), a part's (`ROOM`).
pub fn glass(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.9,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

pub const WALL: Color = Color::srgba(0.2, 0.45, 0.95, 0.13);
pub const ROOM: Color = Color::srgba(1.0, 0.8, 0.2, 0.5);

/// `points` as arrows the way what joins there goes, the openings with their frames, in one mesh.
pub fn points<'a>(points: impl IntoIterator<Item = &'a Point>) -> Mesh {
    const LONG: f32 = 0.1;
    const THICK: f32 = 0.008;
    let mut b = Builder::default();
    for Point { pose, opening, .. } in points {
        let [to, up, side] = super::columns(&pose.axes);
        let tip = pose.at + to * LONG;
        b.cuboid(pose.at, Vec3::splat(2.0 * THICK), [1.0, 1.0, 1.0]);
        b.bar(pose.at, tip, THICK, [0.95, 0.35, 0.1]);
        for way in [up, -up, side, -side] {
            b.bar(tip, tip - to * 0.03 + way * 0.02, THICK, [0.95, 0.35, 0.1]);
        }
        if let Some([wide, high]) = *opening {
            let corner = |s: f32, u: f32| pose.at + side * (s * wide / 2.0) + up * (u * high / 2.0);
            let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
            for (n, (s, u)) in corners.into_iter().enumerate() {
                let (t, v) = corners[(n + 1) % 4];
                b.bar(corner(s, u), corner(t, v), THICK, [0.2, 0.8, 0.3]);
            }
        }
    }
    b.build()
}
