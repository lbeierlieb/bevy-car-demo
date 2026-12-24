//! Mirrors that show the world: the door mirrors and the interior rear-view mirror of our
//! car, in the driver's view only (local and cosmetic). The model marks each mirror's
//! glass (the `Mirror` tone, `Model::mirrors`); a car whose model has none shows none.
//!
//! Each mirror is a camera at the driver's eye reflected in the glass's plane, looking
//! through the glass, with an off-axis frustum fitted to the glass's outline
//! (`MirrorProjection`, infinite reverse-Z as bevy's perspective; its near plane just in
//! front of the glass, so the housing and the door behind it are clipped). It renders
//! into an image the glass shows: the glass's faces take UVs from their place in the
//! outline (`Glass::uv`, fixed per model), and the picture lands as a mirror shows it (the
//! line from the reflected eye to a point crosses the plane where the line from the eye to
//! the point's reflection does, which is also where the flip comes from). The view
//! follows the eye. A door mirror's window is widened by the model's `convex` share while
//! its UVs still span the outline: a wider, smaller picture, as from convex glass.
//!
//! The mirror cameras render linear HDR (`Hdr`, `Tonemapping::None`, an `Rgba16Float`
//! image, no bloom, grade, antialiasing or motion blur) and the glass is unlit, so the main
//! view's tonemapping and grade (or the in-shader tonemapping without post-processing)
//! treat the reflection as the world seen directly; lamps at night stay over 1.
//!
//! What it costs: bevy gives every active camera its own visibility, extraction, queues
//! and sorts, and the sun's cascades (no opt-out per camera): `MirrorProjection`'s corners
//! for the cascades are a small box far above (`SHADOWLESS_UP`), so their shadow passes
//! draw nothing and the mirrors' world is lit throughout (no shadows in mirrors). A camera
//! is spawned only for the fitted mirrors the setting includes (`Graphics::mirrors`), and
//! is active only in the driver's view (not watching, in a shop's scene or with the map
//! open), with the eye in front of its glass and the glass in the main camera's frustum;
//! otherwise inactive, which bevy skips entirely. Every active mirror is drawn every frame
//! (predictable costs). The mirrors draw to `FAR` and leave out what's only on the main
//! camera's layer (`MAIN_ONLY`: the chunks' `Fine` layer, the crops).

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::{Aabb, Frustum};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraProjection, Hdr, ImageRenderTarget, RenderTarget, SubCameraView};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::Vec3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::adjust::mirror_tilt;
use crate::body::model::{MirrorKind, Model};
use crate::camera::{ChaseCamera, Watched};
use crate::car::Car;
use crate::graphics::{Graphics, Mirrors};
use crate::looks::Looks;

/// The render layer only the main 3D camera has (with layer 0): what the mirrors leave
/// out (the chunks' `Fine` layer, the crops' canopy and tufts).
pub const MAIN_ONLY: usize = 2;
/// How far the mirrors draw (m; what's further is culled).
pub const FAR: f32 = 250.0;
/// The mirrors' near plane stands this far in front of the glass (m).
const NEAR_GAP: f32 = 0.01;
/// The eye must be at least this far in front of a glass for it to show anything (m).
const MIN_EYE: f32 = 0.05;
/// How far the picture lies over the model's glass (m).
const LIFT: f32 = 0.003;
/// How much light the glass gives back.
const REFLECTANCE: f32 = 0.85;
/// The mirror cameras draw before the main view.
const ORDER: isize = -1;
/// The sun's cascades for a mirror view are a small box this far above it (m), where
/// nothing is: no shadows in mirrors (see the module's header).
const SHADOWLESS_UP: f32 = 10_000.0;

pub struct MirrorsPlugin;

impl Plugin for MirrorsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Fitted>()
            // After the client's despawns (`car::Placed`): the glass goes onto our car.
            .add_systems(Update, fit.after(crate::car::Placed))
            .add_systems(
                PostUpdate,
                aim.before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// A mirror's camera.
#[derive(Component)]
pub struct MirrorCamera;

/// The main 3D camera (or the editors'): a `Camera3d` that isn't a mirror's. Every query
/// for "the" 3D camera filters by it.
pub type MainView = (With<Camera3d>, Without<MirrorCamera>);

/// The cameras that take the weather's fog: the main one and the mirrors'.
pub type Fogged = Or<(With<ChaseCamera>, With<MirrorCamera>)>;

/// The picture on a mirror's glass.
#[derive(Component)]
pub struct MirrorPicture;

/// A mirror's glass in the car's frame: its plane and outline, fixed per model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub kind: MirrorKind,
    /// The outline's middle, on the plane, and the plane's normal (out of the reflecting
    /// side).
    pub centre: Vec3,
    pub normal: Vec3,
    /// Across the glass (`normal × up`) and up it (as near the car's up as the plane
    /// allows), and the outline's half sizes along them.
    pub across: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    /// How much wider it shows than flat glass of its outline would (1: flat).
    pub widen: f32,
    /// How far its edge stands out of the plane of the model's glass, turned (m): the picture begins past
    /// it, or the mirror's own cup would be in it.
    pub stands_out: f32,
}

impl Glass {
    /// The glass of `triangles` (in the car's frame), facing the way they do on the whole;
    /// none for no area.
    pub fn of(kind: MirrorKind, triangles: &[[Vec3; 3]], widen: f32) -> Option<Self> {
        let (mut facing, mut area, mut middle) = (Vec3::ZERO, 0.0, Vec3::ZERO);
        for t in triangles {
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            facing += n;
            area += n.length();
            middle += (t[0] + t[1] + t[2]) / 3.0 * n.length();
        }
        let normal = facing.try_normalize()?;
        let middle = middle / area;
        let up = (Vec3::Y - normal * normal.y)
            .try_normalize()
            .unwrap_or(Vec3::NEG_Z);
        let across = normal.cross(up);
        let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
        for p in triangles.iter().flatten() {
            let d = *p - middle;
            let at = Vec2::new(d.dot(across), d.dot(up));
            (low, high) = (low.min(at), high.max(at));
        }
        let half = (high - low) / 2.0;
        (half.min_element() > 1e-3).then(|| {
            let mid = (high + low) / 2.0;
            Self {
                kind,
                centre: middle + across * mid.x + up * mid.y,
                normal,
                across,
                up,
                half,
                widen,
                stands_out: 0.0,
            }
        })
    }

    /// Where on the picture a point of the glass shows it (0 to 1 across the outline, from
    /// its top left as the reflected eye sees it).
    pub fn uv(&self, p: Vec3) -> Vec2 {
        let d = p - self.centre;
        Vec2::new(
            0.5 + d.dot(self.across) / (2.0 * self.half.x),
            0.5 - d.dot(self.up) / (2.0 * self.half.y),
        )
    }

    /// The outline's box (flat).
    fn aabb(&self) -> Aabb {
        let (a, u) = (self.across * self.half.x, self.up * self.half.y);
        let corners = [a + u, a - u, -a + u, -a - u].map(|c| self.centre + c);
        let (low, high) = corners
            .iter()
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), c| (l.min(*c), h.max(*c)));
        Aabb::from_min_max(low, high)
    }

    /// The camera showing what the glass shows an eye at `eye` (both in the car's frame):
    /// where it is (the eye reflected in the plane, looking through the glass) and its
    /// projection; none with the eye behind the glass or too near it.
    pub fn view(&self, eye: Vec3) -> Option<(Transform, MirrorProjection)> {
        let d = (eye - self.centre).dot(self.normal);
        if d < MIN_EYE {
            return None;
        }
        let from = eye - 2.0 * d * self.normal;
        let rotation = Quat::from_mat3(&Mat3::from_cols(self.across, self.up, -self.normal));
        // The outline as the reflected eye sees it, at its depth d, then at the near plane.
        let offset = self.centre - eye;
        let middle = Vec2::new(offset.dot(self.across), offset.dot(self.up));
        let near = d + NEAR_GAP + self.stands_out;
        let half = self.half * self.widen;
        let (low, high) = ((middle - half) * near / d, (middle + half) * near / d);
        Some((
            Transform::from_translation(from).with_rotation(rotation),
            MirrorProjection {
                left: low.x,
                right: high.x,
                bottom: low.y,
                top: high.y,
                near,
                far: FAR,
            },
        ))
    }

    /// The glass as it stands for eyes at `eye` where the model aims it for ones at `made`: turned about
    /// its middle until they see what those did, and then by `tilt` (degrees, to the right and up). Its
    /// outline as it was: the picture stays on the model's glass.
    pub fn aimed(&self, made: Vec3, eye: Vec3, tilt: [f32; 2]) -> Self {
        if made == eye && tilt == [0.0; 2] {
            return *self;
        }
        let way = |eye: Vec3| (eye - self.centre).normalize_or(self.normal);
        let was = way(made);
        // The way the model's aim shows, which the new normal halves the angle to.
        let shown = 2.0 * was.dot(self.normal) * self.normal - was;
        let normal = (way(eye) + shown).normalize_or(self.normal);
        let turned = Quat::from_rotation_arc(self.normal, normal);
        let (up, across) = (turned * self.up, turned * self.across);
        let tilted = Quat::from_axis_angle(up, tilt[0].to_radians())
            * Quat::from_axis_angle(across, tilt[1].to_radians());
        Self {
            normal: tilted * normal,
            across: tilted * across,
            up: tilted * up,
            stands_out: self.half.length() * (tilted * normal).cross(self.normal).length(),
            ..*self
        }
    }

    /// The picture's size for `longer` pixels along the outline's longer side.
    pub fn pixels(&self, longer: u32) -> UVec2 {
        let scale = longer as f32 / self.half.max_element();
        (self.half * scale).round().as_uvec2().max(UVec2::splat(16))
    }
}

/// A mirror's projection: an off-axis frustum through a window `left` to `right`, `bottom`
/// to `top` at the near plane (`near` in front of the camera), infinite reverse-Z as
/// bevy's perspective; `far` only for culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MirrorProjection {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
    pub near: f32,
    pub far: f32,
}

impl CameraProjection for MirrorProjection {
    fn get_clip_from_view(&self) -> Mat4 {
        let (w, h, n) = (self.right - self.left, self.top - self.bottom, self.near);
        Mat4::from_cols(
            Vec4::new(2.0 * n / w, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 2.0 * n / h, 0.0, 0.0),
            Vec4::new(
                (self.right + self.left) / w,
                (self.top + self.bottom) / h,
                0.0,
                -1.0,
            ),
            Vec4::new(0.0, 0.0, n, 0.0),
        )
    }

    fn get_clip_from_view_for_sub(&self, _: &SubCameraView) -> Mat4 {
        self.get_clip_from_view()
    }

    fn update(&mut self, _: f32, _: f32) {}

    fn far(&self) -> f32 {
        self.far
    }

    /// For the sun's cascades only: a small box far above, where nothing casts, so a
    /// mirror's shadow passes draw nothing (see the module's header).
    fn get_frustum_corners(&self, _: f32, _: f32) -> [Vec3A; 8] {
        let corner = |x: f32, y: f32, z: f32| Vec3A::new(x, SHADOWLESS_UP + y, z - 1.0);
        [
            corner(0.5, -0.5, 0.5),
            corner(0.5, 0.5, 0.5),
            corner(-0.5, 0.5, 0.5),
            corner(-0.5, -0.5, 0.5),
            corner(0.5, -0.5, -0.5),
            corner(0.5, 0.5, -0.5),
            corner(-0.5, 0.5, -0.5),
            corner(-0.5, -0.5, -0.5),
        ]
    }
}

/// The glass of the mirrors of `car` that `which` shows (in the car's frame), with their
/// triangles; none before its model has come.
pub fn glasses(car: &Car, which: Mirrors) -> Vec<(Glass, Vec<[Vec3; 3]>)> {
    if which == Mirrors::Off {
        return Vec::new();
    }
    let chassis = car.setup.build.chassis();
    let Some(model) = Model::get(chassis.body.model) else {
        return Vec::new();
    };
    let dress = crate::items::dress(&car.setup.build.catalogue, &car.setup.car);
    let offset = car.setup.body_offset;
    (model.mirrors(&dress).into_iter())
        .filter(|(kind, _)| which == Mirrors::All || *kind == MirrorKind::Interior)
        .filter_map(|(kind, triangles)| {
            let triangles: Vec<[Vec3; 3]> =
                (triangles.iter()).map(|t| t.map(|p| p + offset)).collect();
            let widen = match kind {
                MirrorKind::Left => 1.0 + model.convex[0],
                MirrorKind::Right => 1.0 + model.convex[1],
                MirrorKind::Interior => 1.0,
            };
            Glass::of(kind, &triangles, widen).map(|glass| (glass, triangles))
        })
        .collect()
}

/// Our car's mirrors as they are: the car, what they were made for, and each mirror's
/// glass, camera and picture.
#[derive(Resource, Default)]
pub struct Fitted {
    car: Option<Entity>,
    made: Vec<Glass>,
    pixels: u32,
    mirrors: Vec<Fitting>,
}

struct Fitting {
    glass: Glass,
    camera: Entity,
    picture: Entity,
}

impl Fitted {
    /// The mirror cameras there are.
    pub fn cameras(&self) -> impl Iterator<Item = Entity> + '_ {
        self.mirrors.iter().map(|m| m.camera)
    }
}

/// Makes our car's mirrors again when what they show changes (another car, its model
/// coming, a mirror fitted or taken off, the settings): a camera, its image and the
/// picture on the glass for each mirror the setting includes; none for one not fitted.
#[allow(clippy::too_many_arguments)]
fn fit(
    mut commands: Commands,
    graphics: Res<Graphics>,
    mut fitted: ResMut<Fitted>,
    cars: Query<(Entity, &Car, Ref<Looks>)>,
    fogs: Query<&DistanceFog, With<ChaseCamera>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut came: Local<Option<u32>>,
) {
    let car = cars.single().ok();
    let models = Model::came();
    let looked = car.is_some_and(|(_, _, looks)| looks.is_changed());
    if car.map(|c| c.0) == fitted.car && !looked && !graphics.is_changed() && *came == Some(models)
    {
        return;
    }
    *came = Some(models);
    let wanted = car.map_or_else(Vec::new, |(_, car, _)| glasses(car, graphics.mirrors));
    let pixels = graphics.mirror_resolution.pixels();
    let made: Vec<Glass> = wanted.iter().map(|(glass, _)| *glass).collect();
    if car.map(|c| c.0) == fitted.car && made == fitted.made && pixels == fitted.pixels {
        return;
    }
    for old in fitted.mirrors.drain(..) {
        commands.entity(old.camera).try_despawn();
        commands.entity(old.picture).try_despawn();
    }
    (fitted.car, fitted.made, fitted.pixels) = (car.map(|c| c.0), made, pixels);
    let Some((entity, _, _)) = car else {
        return;
    };
    let fog = fogs.single().ok().cloned().unwrap_or_else(crate::fog);
    for (glass, triangles) in wanted {
        let size = glass.pixels(pixels);
        let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba16Float, None);
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
        let image = images.add(image);
        let camera = commands
            .spawn((
                (
                    Camera3d::default(),
                    Camera {
                        order: ORDER,
                        is_active: false,
                        ..default()
                    },
                    RenderTarget::Image(ImageRenderTarget {
                        handle: image.clone(),
                        scale_factor: 1.0,
                    }),
                    Projection::custom(MirrorProjection {
                        left: -1.0,
                        right: 1.0,
                        bottom: -1.0,
                        top: 1.0,
                        near: 1.0,
                        far: FAR,
                    }),
                ),
                (Hdr, Tonemapping::None, DebandDither::Disabled, Msaa::Off),
                RenderLayers::layer(0),
                fog.clone(),
                MirrorCamera,
            ))
            .id();
        let material = materials.add(StandardMaterial {
            base_color: Color::linear_rgb(REFLECTANCE, REFLECTANCE, REFLECTANCE),
            base_color_texture: Some(image),
            unlit: true,
            ..default()
        });
        let picture = commands
            .spawn((
                Mesh3d(meshes.add(picture_mesh(&glass, &triangles))),
                MeshMaterial3d(material),
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
                MirrorPicture,
                ChildOf(entity),
            ))
            .id();
        fitted.mirrors.push(Fitting {
            glass,
            camera,
            picture,
        });
    }
}

/// The glass's triangles a little over it, with the picture's UVs.
fn picture_mesh(glass: &Glass, triangles: &[[Vec3; 3]]) -> Mesh {
    let lift = glass.normal * LIFT;
    let positions: Vec<Vec3> = triangles.iter().flatten().map(|p| *p + lift).collect();
    let uvs: Vec<Vec2> = triangles.iter().flatten().map(|p| glass.uv(*p)).collect();
    // Each triangle wound to face out of the glass.
    let indices = (0..triangles.len() as u32)
        .flat_map(|i| {
            let t = &triangles[i as usize];
            let out = (t[1] - t[0]).cross(t[2] - t[0]).dot(glass.normal) >= 0.0;
            let k = 3 * i;
            if out {
                [k, k + 1, k + 2]
            } else {
                [k, k + 2, k + 1]
            }
        })
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![glass.normal; positions.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// Whether the mirrors may show anything now: in the driver's view of our car (its eye in
/// the car's frame), not watching another, not in a shop's scene, the map closed.
pub fn seat_eye(
    camera: &ChaseCamera,
    watched: &Watched,
    away: bool,
    map_open: bool,
) -> Option<Vec3> {
    (watched.0.is_none() && !away && !map_open)
        .then(|| camera.seat_eye())
        .flatten()
}

/// Puts each mirror's camera where the eye's reflection is, and sets it going only while
/// its glass is seen (the eye in front of it, the glass in the main camera's frustum); its
/// picture is shown then only.
#[allow(clippy::type_complexity)]
fn aim(
    fitted: Res<Fitted>,
    (away, map, watched): (
        Option<Res<crate::car::Away>>,
        Option<Res<crate::map::MapView>>,
        Res<Watched>,
    ),
    cars: Query<(&Transform, &Car), (Without<ChaseCamera>, Without<MirrorCamera>)>,
    main: Query<(&ChaseCamera, &Transform, &Projection), Without<MirrorCamera>>,
    mut cameras: Query<
        (&mut Camera, &mut Transform, &mut Projection),
        (With<MirrorCamera>, Without<ChaseCamera>, Without<Car>),
    >,
    mut pictures: Query<&mut Visibility, With<MirrorPicture>>,
) {
    if fitted.mirrors.is_empty() {
        return;
    }
    let car = fitted.car.and_then(|car| cars.get(car).ok());
    let seen = main
        .single()
        .ok()
        .zip(car)
        .and_then(|((camera, view, lens), (car, _))| {
            let away = away.is_some_and(|away| away.0);
            let map_open = map.is_some_and(|map| map.open);
            let eye = seat_eye(camera, &watched, away, map_open)?;
            let frustum = lens.compute_frustum(&GlobalTransform::from(*view));
            Some((eye, frustum, *car))
        });
    for mirror in &fitted.mirrors {
        let shown = seen.and_then(|(eye, frustum, car)| {
            let setup = &cars.get(fitted.car?).ok()?.1.setup;
            let tilt = mirror_tilt(&setup.build.catalogue, &setup.car, mirror.glass.kind);
            let sits = setup.eye + setup.eyes_moved;
            let glass = mirror.glass.aimed(setup.eye, sits, tilt);
            let (local, projection) = glass.view(eye)?;
            in_view(&frustum, &mirror.glass, &car).then(|| (car * local, projection))
        });
        if let Ok((mut camera, mut transform, mut lens)) = cameras.get_mut(mirror.camera) {
            if camera.is_active != shown.is_some() {
                camera.is_active = shown.is_some();
            }
            if let Some((place, projection)) = shown {
                transform.set_if_neq(place);
                let same = matches!(&*lens, Projection::Custom(custom)
                    if custom.get::<MirrorProjection>() == Some(&projection));
                if !same {
                    *lens = Projection::custom(projection);
                }
            }
        }
        if let Ok(mut visibility) = pictures.get_mut(mirror.picture) {
            visibility.set_if_neq(if shown.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

/// Whether the glass (in the frame of `car`) is in `frustum`.
fn in_view(frustum: &Frustum, glass: &Glass, car: &Transform) -> bool {
    frustum.intersects_obb(&glass.aabb(), &car.compute_affine(), true, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the line from `a` to `b` crosses the glass's plane.
    fn crossing(glass: &Glass, a: Vec3, b: Vec3) -> Vec3 {
        let (da, db) = (
            (a - glass.centre).dot(glass.normal),
            (b - glass.centre).dot(glass.normal),
        );
        a + (b - a) * da / (da - db)
    }

    /// Where a camera with `transform` and `projection` puts `p` on its picture (0 to 1
    /// from the top left), and its depth (reverse-Z: 1 at the near plane).
    fn on_picture(transform: &Transform, projection: &MirrorProjection, p: Vec3) -> (Vec2, f32) {
        let view = transform.compute_affine().inverse().transform_point3(p);
        let clip = projection.get_clip_from_view() * view.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        (Vec2::new(0.5 + ndc.x / 2.0, 0.5 - ndc.y / 2.0), ndc.z)
    }

    /// A glass 0.2 × 0.1 m at `centre` facing `normal` (two triangles).
    fn glass_at(kind: MirrorKind, centre: Vec3, normal: Vec3, widen: f32) -> Glass {
        let normal = normal.normalize();
        let up = (Vec3::Y - normal * normal.y).normalize();
        let across = normal.cross(up);
        let (a, u) = (across * 0.1, up * 0.05);
        // Counter-clockwise seen from where it faces.
        let [p, q, r, s] = [-a - u, -a + u, a + u, a - u].map(|c| centre + c);
        Glass::of(kind, &[[p, q, r], [p, r, s]], widen).unwrap()
    }

    /// The driver on the left at about 1.1 m, an interior mirror ahead in the middle
    /// facing back at them, and a door mirror out to the left.
    const EYE: Vec3 = Vec3::new(-0.36, 1.1, 0.4);

    /// Eyes elsewhere than the model aims a glass for see in it what those would have, and its tilt
    /// turns what they see; the picture stays on the model's glass.
    #[test]
    fn a_glass_aims_itself_at_the_seat() {
        let centre = Vec3::new(-0.95, 0.95, -0.4);
        let glass = glass_at(MirrorKind::Left, centre, Vec3::new(0.35, 0.05, 1.0), 1.0);
        assert_eq!(glass.aimed(EYE, EYE, [0.0; 2]).normal, glass.normal);
        // What's seen in the glass's middle: the way from there.
        let seen = |glass: &Glass, eye: Vec3| {
            let to = (eye - glass.centre).normalize();
            2.0 * to.dot(glass.normal) * glass.normal - to
        };
        let made = seen(&glass, EYE);
        let lower = EYE + Vec3::new(0.0, -0.05, 0.08);
        let aimed = glass.aimed(EYE, lower, [0.0; 2]);
        assert!((seen(&aimed, lower) - made).length() < 1e-5);
        assert!((seen(&glass, lower) - made).length() > 0.03);
        // Its frame is still one, and its corners still the model's.
        assert!(aimed.across.dot(aimed.up).abs() < 1e-6);
        assert_eq!((aimed.half, aimed.centre), (glass.half, glass.centre));
        // To the right and up: seen twice as far.
        for (tilt, way) in [([4.0, 0.0], Vec3::X), ([0.0, 4.0], Vec3::Y)] {
            let turned = seen(&glass.aimed(EYE, lower, tilt), lower);
            let by = turned.angle_between(made).to_degrees();
            assert!((by - 8.0).abs() < 0.7, "{by}");
            assert!((turned - made).dot(way) > 0.1, "{tilt:?}: {turned} {made}");
        }
        let (transform, _) = glass.aimed(EYE, lower, [0.0, 4.0]).view(lower).unwrap();
        assert!(transform.is_finite());
    }

    /// A point seen in the mirror lands on the glass where geometry says: on the line from
    /// the eye to the point's reflection, as the mirror's camera puts it on the picture.
    #[test]
    fn a_point_seen_in_the_mirror_lands_where_the_reflection_says() {
        let glasses = [
            glass_at(
                MirrorKind::Interior,
                Vec3::new(0.0, 1.2, -0.1),
                Vec3::new(-0.3, -0.1, 1.0),
                1.0,
            ),
            glass_at(
                MirrorKind::Left,
                Vec3::new(-0.95, 0.95, -0.4),
                Vec3::new(0.35, 0.05, 1.0),
                1.0,
            ),
        ];
        for glass in glasses {
            let (transform, projection) = glass.view(EYE).unwrap();
            // Points behind the car, left, right, high and low.
            for p in [
                Vec3::new(0.0, 1.0, 20.0),
                Vec3::new(-3.0, 0.5, 15.0),
                Vec3::new(2.0, 1.5, 8.0),
                Vec3::new(-1.5, 0.3, 30.0),
            ] {
                let reflected = p - 2.0 * (p - glass.centre).dot(glass.normal) * glass.normal;
                let on_glass = crossing(&glass, EYE, reflected);
                let (uv, depth) = on_picture(&transform, &projection, p);
                let expected = glass.uv(on_glass);
                assert!(
                    uv.distance(expected) < 1e-3,
                    "{:?} {p}: {uv} where {expected}",
                    glass.kind
                );
                assert!(depth > 0.0 && depth < 1.0, "{depth}");
            }
        }
    }

    /// A widened mirror shows the same point nearer the picture's middle, by the widening:
    /// the whole picture on the glass, a wider view.
    #[test]
    fn a_widened_mirror_shows_more_smaller() {
        let normal = Vec3::new(0.35, 0.05, 1.0);
        let at = Vec3::new(-0.95, 0.95, -0.4);
        let flat = glass_at(MirrorKind::Left, at, normal, 1.0);
        let wide = glass_at(MirrorKind::Left, at, normal, 1.5);
        let (flat_place, flat_lens) = flat.view(EYE).unwrap();
        let (wide_place, wide_lens) = wide.view(EYE).unwrap();
        assert_eq!(flat_place, wide_place);
        let p = Vec3::new(-2.0, 0.8, 12.0);
        let (a, _) = on_picture(&flat_place, &flat_lens, p);
        let (b, _) = on_picture(&wide_place, &wide_lens, p);
        assert!(((a - 0.5) - (b - 0.5) * 1.5).length() < 1e-3, "{a} {b}");
        // The window is that much wider.
        let width = |l: &MirrorProjection| l.right - l.left;
        assert!((width(&wide_lens) / width(&flat_lens) - 1.5).abs() < 1e-4);
    }

    /// What's behind the glass (the housing, the door) is clipped by the near plane, and
    /// the eye behind the glass sees nothing in it.
    #[test]
    fn behind_the_glass_is_clipped() {
        let glass = glass_at(
            MirrorKind::Interior,
            Vec3::new(0.0, 1.2, -0.1),
            Vec3::new(-0.3, -0.1, 1.0),
            1.0,
        );
        let (transform, projection) = glass.view(EYE).unwrap();
        let behind = glass.centre - glass.normal * 0.03;
        let (_, depth) = on_picture(&transform, &projection, behind);
        assert!(depth > 1.0, "{depth}");
        // The glass itself is just beyond the near plane too.
        let (_, depth) = on_picture(&transform, &projection, glass.centre);
        assert!(depth > 1.0, "{depth}");
        assert!(glass.view(glass.centre - glass.normal * 0.5).is_none());
        assert!(glass.view(glass.centre + glass.normal * 0.01).is_none());
    }

    /// Left and right as a mirror shows them: in the rear-view mirror a car passing on the
    /// left shows on the glass's left as the driver sees it, the horizon level.
    #[test]
    fn left_stays_left_and_the_horizon_level() {
        let glass = glass_at(
            MirrorKind::Interior,
            Vec3::new(0.0, 1.2, -0.1),
            Vec3::new(-0.3, -0.1, 1.0),
            1.0,
        );
        let (transform, projection) = glass.view(EYE).unwrap();
        // Behind (+z), to the left (-x) and to the right.
        let (l, _) = on_picture(&transform, &projection, Vec3::new(-4.0, 1.0, 20.0));
        let (r, _) = on_picture(&transform, &projection, Vec3::new(4.0, 1.0, 20.0));
        // On the glass, in the car's frame: the left one's place further left (-x).
        let place = |uv: Vec2| {
            glass.centre
                + glass.across * (uv.x - 0.5) * 2.0 * glass.half.x
                + glass.up * (0.5 - uv.y) * 2.0 * glass.half.y
        };
        assert!(place(l).x < place(r).x, "{l} {r}");
        // Two points at the same height far behind land at the same height on the glass.
        let (a, _) = on_picture(&transform, &projection, Vec3::new(-30.0, 1.1, 400.0));
        let (b, _) = on_picture(&transform, &projection, Vec3::new(30.0, 1.1, 400.0));
        assert!((place(a).y - place(b).y).abs() < 2e-3, "{a} {b}");
        // Something higher shows higher.
        let (low, _) = on_picture(&transform, &projection, Vec3::new(0.0, 0.5, 20.0));
        let (high, _) = on_picture(&transform, &projection, Vec3::new(0.0, 3.0, 20.0));
        assert!(place(high).y > place(low).y);
    }

    /// An app with the mirrors and our Corwin standing still at the origin, the 3D
    /// camera in its driver's seat looking ahead; the camera's entity and the car's.
    fn corwin_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Graphics::NICEST)
            .init_resource::<Watched>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(MirrorsPlugin);
        let setup = crate::car::CarSetup::of_trim(&crate::catalogue::builtin(), "corwin.4-7")
            .expect("the Corwin");
        let car = Car::standing(setup, &crate::terrain::Terrain::flat());
        let eye = car.setup.eye;
        let looks = Looks::of(&car.setup);
        let car = app
            .world_mut()
            .spawn((car, looks, Transform::IDENTITY))
            .id();
        let camera = app
            .world_mut()
            .spawn((
                ChaseCamera::seated(Some(eye)),
                Transform::from_translation(eye),
                Projection::Perspective(PerspectiveProjection {
                    fov: crate::camera::DRIVER_FOV,
                    aspect_ratio: 16.0 / 9.0,
                    near: 0.02,
                    ..default()
                }),
            ))
            .id();
        app.update();
        (app, camera, car)
    }

    /// Each mirror camera's kind and whether it's drawing.
    fn cameras(app: &mut App) -> Vec<(MirrorKind, bool)> {
        let fitted = app.world().resource::<Fitted>();
        let kinds: Vec<(MirrorKind, Entity)> = (fitted.mirrors.iter())
            .map(|m| (m.glass.kind, m.camera))
            .collect();
        let world = app.world_mut();
        let all = world
            .query_filtered::<Entity, With<MirrorCamera>>()
            .iter(world)
            .count();
        assert_eq!(all, kinds.len(), "cameras left over");
        (kinds.into_iter())
            .map(|(kind, camera)| (kind, world.get::<Camera>(camera).unwrap().is_active))
            .collect()
    }

    /// From the Corwin's seat: a camera for each of its three mirrors, drawing only while
    /// its glass is in view (the right one off to the side until the head turns), none
    /// drawing outside the driver's view; the setting leaves out mirrors, and a door
    /// mirror taken off has no camera.
    #[test]
    fn mirror_cameras_draw_only_what_the_driver_sees() {
        use MirrorKind::*;
        let (mut app, camera, car) = corwin_app();
        assert_eq!(
            cameras(&mut app),
            [(Left, true), (Right, false), (Interior, true)]
        );
        // The head turned right: the right one, not the left.
        app.world_mut()
            .get_mut::<Transform>(camera)
            .unwrap()
            .rotation = Quat::from_rotation_y(-1.0);
        app.update();
        assert_eq!(
            cameras(&mut app),
            [(Left, false), (Right, true), (Interior, true)]
        );
        // The chase view, watching another, a shop's scene: none drawing.
        *app.world_mut().get_mut::<ChaseCamera>(camera).unwrap() = ChaseCamera::seated(None);
        app.update();
        assert!(cameras(&mut app).iter().all(|(_, on)| !on));
        let eye = app.world().get::<Car>(car).unwrap().setup.eye;
        *app.world_mut().get_mut::<ChaseCamera>(camera).unwrap() = ChaseCamera::seated(Some(eye));
        app.world_mut().resource_mut::<Watched>().0 = Some(car);
        app.update();
        assert!(cameras(&mut app).iter().all(|(_, on)| !on));
        app.world_mut().resource_mut::<Watched>().0 = None;
        app.insert_resource(crate::car::Away(true));
        app.update();
        assert!(cameras(&mut app).iter().all(|(_, on)| !on));
        app.insert_resource(crate::car::Away(false));
        app.update();
        assert!(cameras(&mut app).iter().any(|(_, on)| *on));
        // The rear-view mirror only, then none.
        app.world_mut().resource_mut::<Graphics>().mirrors = Mirrors::RearView;
        app.update();
        assert_eq!(cameras(&mut app), [(Interior, true)]);
        app.world_mut().resource_mut::<Graphics>().mirrors = Mirrors::Off;
        app.update();
        assert!(cameras(&mut app).is_empty());
        // All again, and the left door mirror taken off: no camera for it.
        app.world_mut().resource_mut::<Graphics>().mirrors = Mirrors::All;
        let mut car_now = app.world_mut().get_mut::<Car>(car).unwrap();
        let catalogue = car_now.setup.build.catalogue.clone();
        let mirror = crate::items::Kind::Body(crate::items::Panel::Mirror);
        assert!(unfit_first(&catalogue, &mut car_now.setup.car, mirror));
        let looks = Looks::of(&car_now.setup);
        *app.world_mut().get_mut::<Looks>(car).unwrap() = looks;
        app.update();
        let left: Vec<MirrorKind> = cameras(&mut app).into_iter().map(|(k, _)| k).collect();
        assert_eq!(left, [Right, Interior]);
    }

    /// Takes the first part of `kind` off `item` (anywhere in its tree).
    fn unfit_first(
        catalogue: &crate::catalogue::Catalogue,
        item: &mut crate::items::Item,
        kind: crate::items::Kind,
    ) -> bool {
        for slot in &mut item.slots {
            let Some(child) = slot else {
                continue;
            };
            if child.def(catalogue).kind == kind {
                *slot = None;
                return true;
            }
            if unfit_first(catalogue, child, kind) {
                return true;
            }
        }
        false
    }

    /// The picture's size: the longer side as asked, the other in proportion.
    #[test]
    fn pictures_keep_the_glass_proportions() {
        let glass = glass_at(MirrorKind::Interior, Vec3::ZERO, Vec3::Z, 1.0);
        assert_eq!(glass.pixels(512), UVec2::new(512, 256));
        assert_eq!(glass.pixels(256), UVec2::new(256, 128));
    }
}
