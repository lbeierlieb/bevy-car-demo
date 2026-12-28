//! Map of the whole area (M, or a wheel button bound to "Map"): the ground in its land use
//! colours as one image, with roads, houses and the cars drawn on top (the app's own,
//! and whatever others it lists in `MapCars`, e.g. other players). Drag to move,
//! scroll to zoom. A click is a `MapClicked` message for whatever the app does with it
//! (the editor flies there, the game sets the destination: `directions`). Driving goes
//! on underneath. The ground image is built a few rows per frame from startup, so the
//! map opens at once.

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, pos2, vec2};
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

mod directions;
mod minimap;
mod near;

pub use directions::{Directions, DirectionsPlugin};
pub use minimap::{Minimap, MinimapPlugin, MinimapSize, Room, ShowMinimap};
use near::Near;

use crate::buildings::Footprint;
use crate::car::Car;
use crate::input::{Action, Input, Profile, WheelConfig, WheelInput, input_label};
use crate::menu::nav::{Device, MenuInput};
use crate::terrain::{self, RoadKind, Terrain};

/// Metres per pixel of the ground image: Gerach's is 1872 × 1689, within the 2048 that
/// every GPU (and WebGL2) supports as a texture size, and 12 MiB.
pub const PIXEL: f32 = 10.0;
/// Houses are drawn when zoomed in to fewer metres per screen point than this.
const HOUSES_BELOW: f32 = 3.0;
/// Closest zoom (metres per screen point).
const MIN_SCALE: f32 = 0.2;
/// The zoom it first opens at (metres per screen point), the car in the middle: some kilometres of
/// the land round it (the whole map where that's less).
const FIRST_SCALE: f32 = 6.0;
/// Narrowest a road is drawn, in screen points, however far out the map is zoomed.
const MIN_ROAD_WIDTH: f32 = 1.5;
/// How fast a pad moves the map (screen heights per second) and zooms (e-folds per
/// second).
const PAN: f32 = 0.8;
const ZOOM_RATE: f32 = 2.0;
/// Time per frame spent building the ground image until it's done (it takes about 0.1 s
/// natively).
const BUILD_BUDGET: Duration = Duration::from_millis(3);

const BACKGROUND: Color32 = Color32::from_rgb(28, 30, 34);
const PANEL: Color32 = Color32::from_rgba_premultiplied(10, 12, 16, 190);
const HOUSE: Color32 = Color32::from_rgb(150, 82, 66);
/// Paths (footways, cycleways, forest paths): a thin light line (screen points).
const PATH: Color32 = Color32::from_rgb(214, 204, 178);
const PATH_WIDTH: f32 = 1.0;
const TEXT: Color32 = Color32::from_rgb(235, 235, 230);

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MapView>()
            .init_resource::<MapMarks>()
            .init_resource::<MapLines>()
            .init_resource::<MapLegend>()
            .init_resource::<MapTargets>()
            .init_resource::<MapCars>()
            .add_message::<MapClicked>()
            .add_systems(Update, toggle.in_set(crate::menu::nav::MenuSet::Windows))
            .add_systems(
                PreUpdate,
                take_arrows
                    .after(bevy::input::InputSystems)
                    .before(crate::input::ReadWheel),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (
                    prepare.run_if(|view: Res<MapView>| view.layers.is_none()),
                    draw.run_if(|view: Res<MapView>| view.open),
                )
                    .chain(),
            );
    }
}

/// Spots an app wants on the map (places, destinations): a dot each, and a label once
/// zoomed in far enough.
/// Each app part's marks under its own key (e.g. "shops"), so they don't overwrite each
/// other's.
#[derive(Resource, Default)]
pub struct MapMarks(pub BTreeMap<&'static str, Vec<MapMark>>);

impl MapMarks {
    pub fn iter(&self) -> impl Iterator<Item = &MapMark> {
        self.0.values().flatten()
    }
}

pub struct MapMark {
    pub at: Vec2,
    pub color: [u8; 3],
    pub label: String,
    /// The label shows when zoomed in to fewer metres per screen point than this
    /// (`f32::INFINITY`: always).
    pub label_below: f32,
    /// The dot's radius (screen points; `MARK_RADIUS` for most).
    pub radius: f32,
}

/// A mark's usual radius on the map (screen points).
pub const MARK_RADIUS: f32 = 6.0;

/// Lines an app wants on the map (a race's route), over the roads and under the marks,
/// each part's under its own key.
#[derive(Resource, Default)]
pub struct MapLines(pub BTreeMap<&'static str, Vec<MapLine>>);

pub struct MapLine {
    /// Map points (x east, z south).
    points: Vec<Vec2>,
    color: [u8; 3],
    /// Screen points wide.
    width: f32,
    /// Drawn wider under it in this colour.
    outline: Option<[u8; 3]>,
    /// The boxes round each `BOXED` stretches between points: only those in view are drawn, so a
    /// long line costs the minimap little more than what of it is there.
    boxes: Vec<(Vec2, Vec2)>,
    /// It begins on the stretch after this point, which is moved there (kept: where it was).
    begun: (usize, Vec2),
}

/// Stretches of a `MapLine` to a box.
const BOXED: usize = 16;
/// How much wider an outline is than its line (screen points, both sides together).
const OUTLINE: f32 = 3.0;

impl MapLine {
    /// `color`ed and `width` screen points wide, through `points`.
    pub fn new(points: Vec<Vec2>, color: [u8; 3], width: f32) -> Self {
        let boxes = (0..points.len().saturating_sub(1))
            .step_by(BOXED)
            .map(|i| {
                let points = &points[i..=(i + BOXED).min(points.len() - 1)];
                (points.iter()).fold((points[0], points[0]), |(lo, hi), &p| {
                    (lo.min(p), hi.max(p))
                })
            })
            .collect();
        Self {
            begun: (0, points.first().copied().unwrap_or_default()),
            points,
            color,
            width,
            outline: None,
            boxes,
        }
    }

    pub fn outlined(mut self, color: [u8; 3]) -> Self {
        self.outline = Some(color);
        self
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    /// Has it begin at `at`, on the stretch from its point `i` to the next, nothing of it drawn
    /// before (until the next call).
    fn begin(&mut self, i: usize, at: Vec2) {
        let (was, point) = self.begun;
        self.points[was] = point;
        self.begun = (i, self.points[i]);
        self.points[i] = at;
    }

    /// Its points from where it begins, those near the box `lo`..`hi` (map points): run by run.
    fn runs(&self, (lo, hi): (Vec2, Vec2)) -> impl Iterator<Item = &[Vec2]> {
        let near = move |b: usize| {
            (self.boxes.get(b)).is_some_and(|&(a, z)| a.cmple(hi).all() && lo.cmple(z).all())
        };
        let begin = self.begun.0;
        let mut b = begin / BOXED;
        std::iter::from_fn(move || {
            while b < self.boxes.len() && !near(b) {
                b += 1;
            }
            let first = b;
            while near(b) {
                b += 1;
            }
            (first < b).then(|| {
                let last = (b * BOXED).min(self.points.len() - 1);
                &self.points[(first * BOXED).max(begin)..=last]
            })
        })
    }

    /// Puts what of it is near the box `around` (map points) into `drawn`; `cut`: see `cut_line`,
    /// for a stroke.
    fn draw<C: Fn(Pos2, Pos2) -> Option<(Pos2, Pos2)>>(
        &self,
        drawn: &mut Vec<Shape>,
        around: (Vec2, Vec2),
        to_screen: impl Fn(Vec2) -> Pos2,
        cut: impl Fn(Stroke) -> C,
    ) {
        let strokes = [
            self.outline.map(|color| (self.width + OUTLINE, color)),
            Some((self.width, self.color)),
        ];
        for (width, [r, g, b]) in strokes.into_iter().flatten() {
            let stroke = Stroke::new(width, Color32::from_rgb(r, g, b));
            let cut = cut(stroke);
            for run in self.runs(around) {
                cut_line(drawn, run, &to_screen, &cut, stroke);
            }
        }
    }
}

/// Where the app points the driver now (a race's next gate, whom an event's bar points at), each
/// part's under its own key: out of the minimap's view, an arrow at its edge. The map (M), which
/// shows all of itself, leaves it to the marks.
#[derive(Resource, Default)]
pub struct MapTargets(pub BTreeMap<&'static str, Vec<MapTarget>>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapTarget {
    pub at: Vec2,
    pub color: [u8; 3],
}

/// What the marks' colours mean, listed in a corner of the map (under keys like
/// `MapMarks`').
#[derive(Resource, Default)]
pub struct MapLegend(pub BTreeMap<&'static str, Vec<([u8; 3], String)>>);

/// Cars other than the app's own to show (other players, as a server tells): an arrow in
/// their paint and a label each.
#[derive(Resource, Default)]
pub struct MapCars(pub Vec<MapCar>);

pub struct MapCar {
    pub at: Vec2,
    /// Which way it points (a unit vector, x east, z south).
    pub forward: Vec2,
    pub color: Color,
    pub label: String,
}

/// A click on the map, at this map point (x east, z south).
#[derive(Message)]
pub struct MapClicked(pub Vec2);

#[derive(Resource)]
pub struct MapView {
    pub open: bool,
    /// What a click does, for the help line; clicks only count with one.
    pub click: Option<&'static str>,
    /// The key that opens and closes it where there are no controls (the editor; elsewhere the
    /// profile's bindings do).
    pub key: KeyCode,
    /// Map point in the middle of the screen (x east, z south).
    center: Vec2,
    /// Metres per screen point; 0 until the map is first drawn, at `FIRST_SCALE`.
    scale: f32,
    /// The ground image while it's being built.
    ground: Option<GroundImage>,
    /// The roads being simplified (after the ground image).
    roads: Option<Simplified>,
    /// The minimap's grid being filled (after the roads).
    near: Option<Near>,
    /// Built from startup (see `prepare`).
    layers: Option<Layers>,
    /// The arrow keys held (x right, y down), taken from the game while it's open.
    arrows: Vec2,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            open: false,
            click: None,
            key: KeyCode::KeyM,
            center: Vec2::ZERO,
            scale: 0.0,
            ground: None,
            roads: None,
            near: None,
            layers: None,
            arrows: Vec2::ZERO,
        }
    }
}

impl MapView {
    /// The map point in the middle of the screen and the metres per screen point.
    pub fn center_scale(&self) -> (Vec2, f32) {
        (self.center, self.scale)
    }

    /// Forgets the drawn layers, so they're built again from the map (after a re-bake).
    pub fn rebuild(&mut self) {
        self.ground = None;
        self.roads = None;
        self.near = None;
        self.layers = None;
    }

    /// Forgets the layers and where it looked: the world is on another map now (joining a
    /// server on it), as before it was first opened.
    pub fn forget_map(&mut self) {
        self.rebuild();
        self.center = Vec2::ZERO;
        self.scale = 0.0;
    }

    /// Draws the map's land (the ground in its colours, paths, roads and, zoomed in,
    /// houses) with `center` in the middle of `screen` at `scale` metres per point, as
    /// the map draws it (also for the map editor's chunk view); whether it's built yet.
    pub fn paint_land(
        &self,
        painter: &egui::Painter,
        terrain: &Terrain,
        screen: Rect,
        center: Vec2,
        scale: f32,
    ) -> bool {
        let Some(layers) = self.layers.as_ref() else {
            return false;
        };
        let (lo, hi) = terrain.bounds();
        let to_screen = |p: Vec2| screen.center() + vec2(p.x - center.x, p.y - center.y) / scale;
        let visible = |lo: Vec2, hi: Vec2| {
            let (a, b) = (to_screen(lo), to_screen(hi));
            Rect::from_min_max(a, b).intersects(screen)
        };
        painter.image(
            layers.ground.id(),
            Rect::from_min_max(to_screen(lo), to_screen(hi)),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        // Paths thin and light under everything else, then streams, tracks and paved
        // roads on top (`Near::order`), each at the coarsest level that is off its
        // points by no more than `OFF_BY` of a screen point, only its pieces on screen.
        let mut lines = Vec::new();
        let level = TOLERANCES.iter().rposition(|&t| t <= OFF_BY * scale);
        for &r in &layers.near.order {
            let r = r as usize;
            let (road, (lo, hi)) = (&terrain.roads[r], layers.road_bounds[r]);
            if !visible(lo, hi) {
                continue;
            }
            let stroke = layers.stroke(road, scale);
            let points = match level {
                Some(level) => layers.roads.road(level, r),
                None => &road.points,
            };
            cut_line(
                &mut lines,
                points,
                to_screen,
                on_screen(screen, stroke),
                stroke,
            );
        }

        painter.extend(lines);

        if scale < HOUSES_BELOW {
            for house in &layers.near.houses {
                if visible(house[0], house[0]) || visible(house[2], house[2]) {
                    let points = house.iter().map(|p| to_screen(*p)).collect();
                    painter.add(Shape::convex_polygon(points, HOUSE, Stroke::NONE));
                }
            }
        }
        true
    }
}

/// For `cut_line`: the stretches that may show on `screen` (grown by the line's half width), whole.
fn on_screen(screen: Rect, stroke: Stroke) -> impl Fn(Pos2, Pos2) -> Option<(Pos2, Pos2)> {
    let clip = screen.expand(stroke.width / 2.0 + 1.0);
    move |a, b| (clip.intersects(Rect::from_two_pos(a, b))).then_some((a, b))
}

/// Puts `points` (map points, `to_screen` taking them onto the screen) as a line into `drawn`:
/// of each stretch between two what `cut` leaves of it (nothing, or from where to where),
/// skipping points closer than `MIN_STEP` to the last one drawn (the last point is always
/// drawn).
fn cut_line(
    drawn: &mut Vec<Shape>,
    points: &[Vec2],
    to_screen: impl Fn(Vec2) -> Pos2,
    cut: impl Fn(Pos2, Pos2) -> Option<(Pos2, Pos2)>,
    stroke: Stroke,
) {
    let Some((&first, rest)) = points.split_first() else {
        return;
    };
    let mut last = to_screen(first);
    let mut run: Vec<Pos2> = Vec::new();
    for (i, &p) in rest.iter().enumerate() {
        let at = to_screen(p);
        if i + 1 < rest.len() && last.distance_sq(at) < MIN_STEP * MIN_STEP {
            continue;
        }
        let kept = cut(last, at);
        if let Some((from, to)) = kept {
            if run.is_empty() {
                run.push(from);
            }
            run.push(to);
        }
        // Where the line leaves, this run of it ends.
        if !run.is_empty() && kept.is_none_or(|(_, to)| to != at) {
            drawn.push(Shape::line(std::mem::take(&mut run), stroke));
        }
        last = at;
    }
    if !run.is_empty() {
        drawn.push(Shape::line(run, stroke));
    }
}

/// The simplified roads' tolerances (metres off the source line at most, Douglas–Peucker; the
/// source, its points about a metre apart, is drawn closer in). The minimap draws the finer
/// ones (`near::LEVELS`). A coarser level (32 m) would need 64 m a point, farther out than the
/// map zooms (1.5 times the whole map's fit) on any usual window.
const TOLERANCES: [f32; 3] = [0.5, 2.0, 8.0];
/// A level is drawn once its tolerance is at most this part of a screen point.
const OFF_BY: f32 = 0.5;
/// Points closer than this to the last one drawn are skipped (screen points).
const MIN_STEP: f32 = 0.5;
/// Roads simplified between looks at the clock.
const ROADS_PER_LOOK: usize = 64;

/// Every road simplified at each of `TOLERANCES`, built a few roads a frame after the
/// ground image (in the map's road order).
struct Simplified {
    /// Per tolerance: the roads' kept points one after another, and where each road's
    /// start (and, one more, the last one's end).
    levels: [(Vec<Vec2>, Vec<u32>); TOLERANCES.len()],
    /// Douglas–Peucker's scratch: which points are kept, the spans still to look at.
    keep: Vec<bool>,
    spans: Vec<(usize, usize)>,
}

impl Simplified {
    fn new() -> Self {
        Self {
            levels: std::array::from_fn(|_| (Vec::new(), vec![0])),
            keep: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// Roads simplified so far.
    fn done(&self) -> usize {
        self.levels[0].1.len() - 1
    }

    /// Simplifies roads for up to `budget`; whether all of them are.
    fn advance(&mut self, roads: &[terrain::Road], budget: Duration) -> bool {
        let start = Instant::now();
        while self.done() < roads.len() {
            let points = &roads[self.done()].points;
            for ((kept, starts), &tolerance) in self.levels.iter_mut().zip(&TOLERANCES) {
                douglas_peucker(points, tolerance, &mut self.keep, &mut self.spans);
                let keep = &self.keep;
                kept.extend(
                    points
                        .iter()
                        .zip(keep)
                        .filter(|(_, k)| **k)
                        .map(|(p, _)| *p),
                );
                starts.push(kept.len() as u32);
            }
            if self.done().is_multiple_of(ROADS_PER_LOOK) && start.elapsed() >= budget {
                break;
            }
        }
        self.done() == roads.len()
    }

    /// Road `r`'s points at level `level` (of `TOLERANCES`).
    fn road(&self, level: usize, r: usize) -> &[Vec2] {
        let (points, starts) = &self.levels[level];
        &points[starts[r] as usize..starts[r + 1] as usize]
    }
}

/// Marks in `keep` the points of `points` that Douglas–Peucker keeps within `tolerance`
/// (metres): the ends, and recursively the point farthest off the line between two kept
/// ones while it's farther than that.
fn douglas_peucker(
    points: &[Vec2],
    tolerance: f32,
    keep: &mut Vec<bool>,
    spans: &mut Vec<(usize, usize)>,
) {
    let n = points.len();
    keep.clear();
    keep.resize(n, false);
    if n == 0 {
        return;
    }
    keep[0] = true;
    keep[n - 1] = true;
    spans.clear();
    spans.push((0, n - 1));
    while let Some((a, b)) = spans.pop() {
        let (from, to) = (points[a], points[b]);
        let span = to - from;
        let length_sq = span.length_squared().max(1e-12);
        let (mut farthest, mut at) = (tolerance, None);
        for (i, &p) in points.iter().enumerate().take(b).skip(a + 1) {
            // Off the segment (not its line: a road may double back past its ends).
            let t = ((p - from).dot(span) / length_sq).clamp(0.0, 1.0);
            let off = p.distance(from + span * t);
            if off > farthest {
                (farthest, at) = (off, Some(i));
            }
        }
        if let Some(i) = at {
            keep[i] = true;
            spans.push((a, i));
            spans.push((i, b));
        }
    }
}

/// The ground in its land use colours, a pixel per `PIXEL` metres, built row by row.
struct GroundImage {
    size: [usize; 2],
    pixels: Vec<Color32>,
}

impl GroundImage {
    fn new(terrain: &Terrain) -> Self {
        let size = image_size(terrain);
        Self {
            size,
            pixels: Vec::with_capacity(size[0] * size[1]),
        }
    }

    /// Builds rows for up to `budget`; whether the image is complete. A streamed map's
    /// pixels are its layer's (`image_bytes` of the whole map).
    fn advance(&mut self, terrain: &Terrain, budget: Duration) -> bool {
        let start = Instant::now();
        let [w, h] = self.size;
        let layer = terrain
            .overview()
            .map(|o| &o.image)
            .filter(|bytes| bytes.len() == w * h);
        while self.pixels.len() < w * h {
            let py = self.pixels.len() / w;
            for px in 0..w {
                let k = py * w + px;
                let byte = match layer {
                    Some(bytes) => bytes[k],
                    None => image_byte(terrain, px, py),
                };
                self.pixels.push(pixel_color(byte, k));
            }
            if start.elapsed() >= budget {
                break;
            }
        }
        self.pixels.len() == w * h
    }
}

/// The ground image's size (pixels).
pub(crate) fn image_size(terrain: &Terrain) -> [usize; 2] {
    let (lo, hi) = terrain.bounds();
    let size = (hi - lo) / PIXEL;
    [size.x as usize, size.y as usize]
}

/// What the ground image shows at pixel (`px`, `py`), as a byte (`pixel_color` makes its
/// colour): 0 off the map (blank), else its land class and one more, with the top bit set
/// where the ground is steep (`terrain::ground_color` tells only that of the slope).
pub(crate) fn image_byte(terrain: &Terrain, px: usize, py: usize) -> u8 {
    let p = (Vec2::new(px as f32, py as f32) + 0.5) * PIXEL + terrain.bounds().0;
    // Chunks that aren't on the map stay blank.
    if !terrain.has(p.x, p.y) {
        return 0;
    }
    // The bare terrain's slope: the roads are drawn over it anyway, and their lookup made
    // this three times slower.
    let up = terrain.land(p.x, p.y).1.y;
    // (Classes past 126 are all drawn as unmapped.)
    let class = terrain.land_class(p.x, p.y).min(126);
    let steep = up < terrain::STEEP;
    (class + 1) | u8::from(steep) << 7
}

/// The whole ground image's bytes (`image_byte`, row by row: a streamed map's layer).
pub(crate) fn image_bytes(terrain: &Terrain) -> Vec<u8> {
    let [w, h] = image_size(terrain);
    (0..h)
        .flat_map(|py| (0..w).map(move |px| image_byte(terrain, px, py)))
        .collect()
}

/// The colour of a pixel of the ground image (`k`: its place, row by row) shown as `byte`.
fn pixel_color(byte: u8, k: usize) -> Color32 {
    if byte == 0 {
        return Color32::TRANSPARENT;
    }
    let up = if byte & 0x80 != 0 { 0.0 } else { 1.0 };
    color32(terrain::ground_color(
        (byte & 0x7f).saturating_sub(1),
        up,
        k,
    ))
}

/// The houses the map draws zoomed in: each one's fitted box's corners (a streamed map's
/// are its layer's, the whole map's).
pub(crate) fn houses(terrain: &Terrain) -> Vec<[Vec2; 4]> {
    if let Some(overview) = terrain.overview() {
        return overview.houses.clone();
    }
    terrain
        .buildings
        .iter()
        .filter_map(|building| Footprint::fit(&building.outline))
        .map(|footprint| footprint.corners())
        .collect()
}

/// Measures building the map view's ground image (tests' `map_memory`); the bytes it
/// holds.
#[cfg(test)]
pub(crate) fn image_memory(terrain: &Terrain) -> isize {
    let (image, took) = crate::terrain::memory::measure(|| {
        let mut image = GroundImage::new(terrain);
        image.advance(terrain, Duration::MAX);
        image
    });
    crate::terrain::memory::line(
        &format!("map view image {} × {}", image.size[0], image.size[1]),
        &took,
    );
    took.held
}

/// What the map draws, prepared once.
struct Layers {
    ground: egui::TextureHandle,
    /// Each road's bounding box, to skip roads off screen.
    road_bounds: Vec<(Vec2, Vec2)>,
    /// The roads simplified for drawing farther out.
    roads: Simplified,
    /// The roads in the order they're drawn, the houses, and what of both is near a place.
    near: Near,
    /// The roads' colours by kind (`RoadKind as usize`).
    colors: [Color32; RoadKind::ALL.len()],
}

impl Layers {
    /// How a road is drawn at `scale` metres a point.
    fn stroke(&self, road: &terrain::Road, scale: f32) -> Stroke {
        if road.path {
            Stroke::new(PATH_WIDTH, PATH)
        } else {
            let width = (road.width / scale).max(MIN_ROAD_WIDTH);
            Stroke::new(width, self.colors[road.kind as usize])
        }
    }

    fn new(
        ctx: &egui::Context,
        terrain: &Terrain,
        image: GroundImage,
        roads: Simplified,
        near: Near,
    ) -> Self {
        let ground = ctx.load_texture(
            "map ground",
            egui::ColorImage::new(image.size, image.pixels),
            egui::TextureOptions::NEAREST,
        );
        let road_bounds = terrain
            .roads
            .iter()
            .map(|road| {
                let lo = road
                    .points
                    .iter()
                    .copied()
                    .reduce(Vec2::min)
                    .unwrap_or_default();
                let hi = road
                    .points
                    .iter()
                    .copied()
                    .reduce(Vec2::max)
                    .unwrap_or_default();
                (lo - road.width, hi + road.width)
            })
            .collect();
        let mut colors = [Color32::BLACK; RoadKind::ALL.len()];
        for kind in RoadKind::ALL {
            colors[kind as usize] = color32(kind.color());
        }
        Self {
            ground,
            road_bounds,
            roads,
            near,
            colors,
        }
    }
}

/// The profile's "Open map" (M) opens it; its "Close map" (M too, the Map mode's) or
/// "back" (Escape) closes it; in the editor the view's key does both. Opening centres the
/// map on the car being driven (without one, where the camera is), at the last zoom (first:
/// `FIRST_SCALE`).
pub(crate) fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut menu_input: Option<ResMut<crate::menu::nav::MenuInput>>,
    wheel: Option<Res<WheelInput>>,
    cars: Query<&Car>,
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    mut view: ResMut<MapView>,
) {
    let close = view.open
        && (wheel.as_ref().is_some_and(|wheel| wheel.map_close)
            || match &mut menu_input {
                Some(input) => input.take_back(),
                None => keys.just_pressed(KeyCode::Escape),
            });
    // In the driving apps, the map's binding in the profile in use (opening; closing is
    // the Map mode's); else (the editor) its key.
    let pressed = match &wheel {
        Some(wheel) => wheel.map && !view.open,
        None => keys.just_pressed(view.key),
    };
    if !(pressed || close) {
        return;
    }
    view.open = !view.open;
    if !view.open {
        return;
    }
    if let Ok(car) = cars.single() {
        view.center = car.body.position.xz();
    } else if let Ok(camera) = camera.single() {
        view.center = camera.translation().xz();
    }
}

/// A cross at `at`, the map's middle.
fn cross(painter: &egui::Painter, at: Pos2) {
    const ARM: (f32, f32) = (5.0, 15.0);
    for (width, color) in [(4.5, Color32::BLACK), (2.0, Color32::WHITE)] {
        for way in [
            vec2(1.0, 0.0),
            vec2(0.0, 1.0),
            vec2(-1.0, 0.0),
            vec2(0.0, -1.0),
        ] {
            let stroke = Stroke::new(width, color);
            painter.line_segment([at + way * ARM.0, at + way * ARM.1], stroke);
        }
    }
}

/// The destination on a panel at the top: its `name`, how `far` it is, a button to clear it. The
/// panel's place, and the button's.
fn destination(painter: &egui::Painter, screen: Rect, name: &str, far: &str) -> (Rect, Rect) {
    const HEIGHT: f32 = 30.0;
    let font = FontId::proportional(15.0);
    let galley = painter.layout_no_wrap(format!("{name}    {far}"), font, TEXT);
    let size = vec2(galley.size().x + 12.0 + HEIGHT, HEIGHT);
    let panel = Align2::CENTER_TOP.anchor_size(screen.center_top() + vec2(0.0, 12.0), size);
    painter.rect_filled(panel, 6.0, PANEL);
    let text = pos2(
        panel.left() + 12.0,
        panel.center().y - galley.size().y / 2.0,
    );
    painter.galley(text, galley, TEXT);
    let clear = Rect::from_min_max(pos2(panel.right() - HEIGHT, panel.top()), panel.max);
    let (at, arm) = (clear.center(), 5.0);
    for way in [vec2(arm, arm), vec2(arm, -arm)] {
        painter.line_segment([at - way, at + way], Stroke::new(2.0, TEXT));
    }
    (panel, clear)
}

/// The map's help line: what moves, zooms and closes it on this `device`, by the `profile` in use
/// (without one, in the editor, by its `key`); `click`: what a click does, or "Set destination" at
/// the cross; `pointer`: where the pointer is, for the mouse.
fn help(
    device: Device,
    profile: Option<&Profile>,
    key: KeyCode,
    click: Option<&str>,
    pointer: &str,
) -> String {
    let bound = |action| profile.map_or_else(Vec::new, |profile| profile.labels(action));
    let named = |actions: &[Action]| {
        let names: Vec<String> = actions.iter().flat_map(|&action| bound(action)).collect();
        names.join(" ")
    };
    let zoom = [Action::MapZoomIn, Action::MapZoomOut];
    let set = click.map_or_else(String::new, |_| named(&[Action::MapDestination]));
    if !matches!(device, Device::Pad | Device::Wheel) {
        // (The default keys are a German keyboard's + and -.)
        let keys = [KeyCode::BracketRight, KeyCode::Slash].map(|key| input_label(Input::Key(key)));
        let zoom = match named(&zoom) {
            _ if profile.is_none() => " or + -".to_string(),
            zoom if zoom == keys.join(" ") => " or + -".to_string(),
            zoom if zoom.is_empty() => zoom,
            zoom => format!(" or {zoom}"),
        };
        let close = match profile {
            None => input_label(Input::Key(key)),
            Some(_) => named(&[Action::MapClose]),
        };
        let close = match close.is_empty() {
            true => "Esc".to_string(),
            false => format!("{close} / Esc"),
        };
        let click = match click {
            None => String::new(),
            Some(does) if set.is_empty() => format!("Click: {does}    "),
            Some(does) => format!("Click or {set}: {does}    "),
        };
        return format!(
            "Drag or arrows: move    Scroll{zoom}: zoom    {click}{close}: close{pointer}"
        );
    }
    let moves = [
        Action::MapUp,
        Action::MapDown,
        Action::MapLeft,
        Action::MapRight,
    ];
    let moves = match named(&moves) {
        // (Not bound, a pad's D-pad and the menu buttons do it.)
        names if names.is_empty() && device == Device::Pad => "D-pad".to_string(),
        names if names.is_empty() => "Menu buttons".to_string(),
        names if names == "DPadUp DPadDown DPadLeft DPadRight" => "D-pad".to_string(),
        names => names,
    };
    [
        (moves, "move"),
        (named(&zoom), "zoom"),
        (set, click.unwrap_or_default()),
        (named(&[Action::MapClose]), "close"),
    ]
    .into_iter()
    .filter(|(names, _)| !names.is_empty())
    .map(|(names, what)| format!("{names}: {what}"))
    .collect::<Vec<_>>()
    .join("    ")
}

/// While the map is open, the arrow keys always move it (whatever the bindings, as in the
/// menus), for as long as they're held: it takes them before the driving reads the keys, so
/// they don't drive the car (whatever else isn't bound in the Map mode still drives). Taken
/// from `ButtonInput` they're gone from it, though still down, until the system repeats the
/// key: so what's held is followed here, by the presses and releases themselves. Not while
/// egui has the keyboard (a menu or a text field over the map).
fn take_arrows(
    mut view: ResMut<MapView>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    egui: Option<Res<EguiWantsInput>>,
    mut events: MessageReader<KeyboardInput>,
    mut unfocused: MessageReader<KeyboardFocusLost>,
    mut held: Local<[bool; 4]>,
) {
    const ARROWS: [(KeyCode, Vec2); 4] = [
        (KeyCode::ArrowUp, Vec2::NEG_Y),
        (KeyCode::ArrowDown, Vec2::Y),
        (KeyCode::ArrowLeft, Vec2::NEG_X),
        (KeyCode::ArrowRight, Vec2::X),
    ];
    for event in events.read() {
        if let Some(i) = ARROWS.iter().position(|(key, _)| *key == event.key_code) {
            held[i] = event.state == ButtonState::Pressed;
        }
    }
    if unfocused.read().count() > 0 {
        *held = [false; 4];
    }
    view.arrows = Vec2::ZERO;
    if !view.open {
        return;
    }
    let typing = egui.is_some_and(|egui| egui.wants_any_keyboard_input());
    for ((key, direction), &held) in ARROWS.into_iter().zip(held.iter()) {
        if held && !typing {
            view.arrows += direction;
        }
        keys.reset(key);
    }
}

/// Builds the ground image, then the simplified roads and the minimap's grid a little every frame
/// from startup (all at once if the map is already open), then the layers.
fn prepare(mut contexts: EguiContexts, terrain: Res<Terrain>, mut view: ResMut<MapView>) -> Result {
    let start = Instant::now();
    let budget = if view.open {
        Duration::MAX
    } else {
        BUILD_BUDGET
    };
    let ground = view
        .ground
        .get_or_insert_with(|| GroundImage::new(&terrain));
    if !ground.advance(&terrain, budget) {
        return Ok(());
    }
    let roads = view.roads.get_or_insert_with(Simplified::new);
    if !roads.advance(&terrain.roads, budget.saturating_sub(start.elapsed())) {
        return Ok(());
    }
    let view = &mut *view;
    let roads = view.roads.as_ref().expect("built above");
    let near = view.near.get_or_insert_with(|| Near::new(&terrain));
    if !near.advance(&terrain, roads, budget.saturating_sub(start.elapsed())) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let image = view.ground.take().expect("built above");
    let roads = view.roads.take().expect("built above");
    let near = view.near.take().expect("built above");
    view.layers = Some(Layers::new(ctx, &terrain, image, roads, near));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut contexts: EguiContexts,
    terrain: Res<Terrain>,
    cars: Query<&Car>,
    (marks, lines, legend, others): (Res<MapMarks>, Res<MapLines>, Res<MapLegend>, Res<MapCars>),
    (mut view, mut clicks): (ResMut<MapView>, MessageWriter<MapClicked>),
    mut directions: Option<ResMut<Directions>>,
    (time, nav): (Res<Time<Real>>, Option<Res<MenuInput>>),
    (wheel, config): (Option<Res<WheelInput>>, Option<Res<WheelConfig>>),
) -> Result {
    let view = &mut *view;
    let ctx = contexts.ctx_mut()?;
    let screen = ctx.content_rect();
    let (lo, hi) = terrain.bounds();
    let fit = ((hi.x - lo.x) / screen.width()).max((hi.y - lo.y) / screen.height()) * 1.05;
    if view.scale <= 0.0 {
        view.scale = FIRST_SCALE.min(fit);
    }
    let clicked = egui::Area::new(egui::Id::new("map"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(screen, crate::menu::kit::MOUSE_ONLY);
            // Drag to move; scroll (or pinch) to zoom about the pointer.
            if response.dragged() {
                let drag = response.drag_delta();
                view.center -= Vec2::new(drag.x, drag.y) * view.scale;
            }
            if let Some(pointer) = response.hover_pos() {
                let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                let zoom = (-scroll * 0.003).exp() / pinch;
                if zoom != 1.0 {
                    let offset =
                        Vec2::new(pointer.x - screen.center().x, pointer.y - screen.center().y);
                    let under = view.center + offset * view.scale;
                    view.scale = (view.scale * zoom).clamp(MIN_SCALE, fit * 1.5);
                    view.center = under - offset * view.scale;
                }
            }
            // The arrow keys, a pad's D-pad (or the menu buttons) and the Map mode's move
            // buttons move, a pad's triggers zoom, choose zooms in a step (from the closest
            // back to the whole map); the Map mode's zoom buttons held zoom too
            // (`Action::MapZoomIn`/`MapZoomOut`, + and - on the keyboard by default).
            let dt = time.delta_secs().min(0.1);
            let moved = wheel.as_ref().map_or(Vec2::ZERO, |wheel| wheel.map_move);
            let arrows = (view.arrows + moved).clamp(Vec2::NEG_ONE, Vec2::ONE);
            let arrows = arrows.clamp_length_max(1.0);
            view.center += arrows * PAN * screen.height() * view.scale * dt;
            if let Some(nav) = &nav {
                view.center += nav.pad_held * PAN * screen.height() * view.scale * dt;
                view.scale *= (-nav.zoom * ZOOM_RATE * dt).exp();
                if nav.confirm {
                    view.scale = if view.scale <= MIN_SCALE * 1.01 {
                        fit
                    } else {
                        view.scale / 2.0
                    };
                }
            }
            let held = match &wheel {
                Some(wheel) => {
                    f32::from(u8::from(wheel.map_zoom_in)) - f32::from(u8::from(wheel.map_zoom_out))
                }
                // The editors have no controls: + and - held.
                None => ui.input(|i| {
                    let down = |keys: &[egui::Key]| keys.iter().any(|&k| i.key_down(k));
                    f32::from(u8::from(down(&[egui::Key::Plus, egui::Key::Equals])))
                        - f32::from(u8::from(down(&[egui::Key::Minus])))
                }),
            };
            view.scale *= (-held * ZOOM_RATE * dt).exp();
            view.scale = view.scale.clamp(MIN_SCALE, fit * 1.5);
            view.center = view.center.clamp(lo, hi);

            let (center, scale) = (view.center, view.scale);
            let clicked = (response.clicked() && view.click.is_some())
                .then(|| response.interact_pointer_pos())
                .flatten();
            let to_screen =
                |p: Vec2| screen.center() + vec2(p.x - center.x, p.y - center.y) / scale;
            let painter = ui.painter_at(screen);
            painter.rect_filled(screen, 0.0, BACKGROUND);
            view.paint_land(&painter, &terrain, screen, center, scale);

            let mut drawn = Vec::new();
            let reach = Vec2::new(screen.width(), screen.height()) / 2.0 * scale;
            let around = (center - reach, center + reach);
            for line in lines.0.values().flatten() {
                line.draw(&mut drawn, around, to_screen, |stroke| {
                    on_screen(screen, stroke)
                });
            }
            painter.extend(drawn);

            for mark in marks.iter() {
                let at = to_screen(mark.at);
                let [r, g, b] = mark.color;
                let color = Color32::from_rgb(r, g, b);
                painter.circle(at, mark.radius, color, Stroke::new(1.5, Color32::BLACK));
                if scale < mark.label_below {
                    label(
                        &painter,
                        at + vec2(12.0, 0.0),
                        Align2::LEFT_CENTER,
                        &mark.label,
                    );
                }
            }

            // The cars as arrows, the one being driven last, larger and outlined in white.
            for other in &others.0 {
                let at = to_screen(other.at);
                arrow(
                    &painter,
                    at,
                    other.forward,
                    8.0,
                    other.color,
                    Color32::BLACK,
                );
                label(
                    &painter,
                    at + vec2(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    &other.label,
                );
            }
            if let Ok(car) = cars.single() {
                let forward = (car.body.rotation * Vec3::NEG_Z)
                    .xz()
                    .normalize_or(Vec2::NEG_Y);
                let at = to_screen(car.body.position.xz());
                arrow(&painter, at, forward, 11.0, car.setup.color, Color32::WHITE);
            }

            // The legend, top left: a dot and what it means per line.
            let legend: Vec<_> = legend.0.values().flatten().collect();
            if !legend.is_empty() {
                let (line, inset) = (20.0, 12.0);
                let size = vec2(170.0, line * legend.len() as f32);
                let rect = Rect::from_min_size(screen.left_top() + vec2(inset, inset), size);
                painter.rect_filled(rect.expand(6.0), 4.0, PANEL);
                for (i, ([r, g, b], text)) in legend.iter().enumerate() {
                    let middle = rect.left_top() + vec2(6.0, line * (i as f32 + 0.5));
                    let color = Color32::from_rgb(*r, *g, *b);
                    painter.circle(middle, 6.0, color, Stroke::new(1.5, Color32::BLACK));
                    painter.text(
                        middle + vec2(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(13.0),
                        TEXT,
                    );
                }
            }

            scale_bar(&painter, screen, scale);
            let device = crate::menu::nav::device(ui.ctx());
            let profile = config.as_deref().map(WheelConfig::profile);
            // What "Set destination" sets it to: the middle, for who has no pointer.
            let aimed = device != Device::Mouse
                && view.click.is_some()
                && profile.is_some_and(|p| p.bindings_of(Action::MapDestination).next().is_some());
            if aimed {
                cross(&painter, screen.center());
            }
            // The destination, top middle, and its clear button.
            let shown = directions.as_deref().and_then(Directions::shown);
            let button = shown.map(|(name, far)| destination(&painter, screen, name, far));
            let clicked = match (clicked, button) {
                (Some(p), Some((panel, clear))) if panel.contains(p) => {
                    if let Some(directions) = directions.as_mut().filter(|_| clear.contains(p)) {
                        directions.clear();
                    }
                    None
                }
                (clicked, _) => clicked.map(|p| {
                    center + Vec2::new(p.x - screen.center().x, p.y - screen.center().y) * scale
                }),
            };
            // Where the pointer is, in map metres (as the server's lists have places).
            let pointer = response.hover_pos().map_or(String::new(), |p| {
                let at =
                    center + Vec2::new(p.x - screen.center().x, p.y - screen.center().y) * scale;
                format!("    x {:.0}  z {:.0}", at.x, at.y)
            });
            let help = help(device, profile, view.key, view.click, &pointer);
            label(
                &painter,
                screen.left_bottom() + vec2(12.0, -12.0),
                Align2::LEFT_BOTTOM,
                &help,
            );
            label(
                &painter,
                screen.right_top() + vec2(-12.0, 12.0),
                Align2::RIGHT_TOP,
                "Map data © OpenStreetMap contributors",
            );
            clicked
        })
        .inner;
    if let Some(target) = clicked {
        clicks.write(MapClicked(target));
    }
    Ok(())
}

/// A car pointing along `forward`, `size` points from its middle to its nose.
fn arrow(
    painter: &egui::Painter,
    at: Pos2,
    forward: Vec2,
    size: f32,
    color: Color,
    outline: Color32,
) {
    let (ahead, side) = (vec2(forward.x, forward.y), vec2(-forward.y, forward.x));
    let points = vec![
        at + ahead * size,
        at - ahead * size * 0.7 + side * size * 0.7,
        at - ahead * size * 0.3,
        at - ahead * size * 0.7 - side * size * 0.7,
    ];
    // Not convex (the notch at the back), so filled as two triangles.
    let fill = color32(color.to_linear().to_f32_array());
    for tri in [[0, 1, 2], [0, 2, 3]] {
        let tri = tri.iter().map(|&i| points[i]).collect();
        painter.add(Shape::convex_polygon(tri, fill, Stroke::NONE));
    }
    painter.add(Shape::closed_line(points, Stroke::new(1.5, outline)));
}

/// A bar of a round length (1, 2 or 5 times a power of ten metres) about 120 points long.
pub(crate) fn scale_bar(painter: &egui::Painter, screen: Rect, scale: f32) {
    let target = 120.0 * scale;
    let power = 10f32.powf(target.log10().floor());
    let metres = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|f| f * power)
        .rfind(|&m| m <= target)
        .unwrap_or(power);
    let length = metres / scale;
    let right = screen.right_bottom() + vec2(-16.0, -16.0);
    let left = right - vec2(length, 0.0);
    let text = if metres >= 1000.0 {
        format!("{} km", metres / 1000.0)
    } else {
        format!("{metres} m")
    };
    let background = Rect::from_min_max(left - vec2(8.0, 26.0), right + vec2(8.0, 6.0));
    painter.rect_filled(background, 4.0, PANEL);
    painter.line(
        vec![left - vec2(0.0, 5.0), left, right, right - vec2(0.0, 5.0)],
        Stroke::new(2.0, TEXT),
    );
    painter.text(
        pos2((left.x + right.x) / 2.0, left.y - 6.0),
        Align2::CENTER_BOTTOM,
        text,
        FontId::proportional(13.0),
        TEXT,
    );
}

/// Text on a dark box, anchored at `at`.
pub(crate) fn label(painter: &egui::Painter, at: Pos2, anchor: Align2, text: &str) {
    let galley = painter.layout_no_wrap(text.into(), FontId::proportional(13.0), TEXT);
    let rect = anchor.anchor_size(at, galley.size());
    painter.rect_filled(rect.expand(6.0), 4.0, PANEL);
    painter.galley(rect.min, galley, TEXT);
}

/// A linear colour (as the meshes use) for egui, which works in sRGB.
fn color32(linear: [f32; 4]) -> Color32 {
    let [r, g, b, _] = Srgba::from(LinearRgba::from_f32_array(linear)).to_u8_array();
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::{Key, keyboard_input_system};

    /// The map opens on the car the first time as every time, and on another map again.
    #[test]
    fn it_opens_on_the_car_the_first_time_too() {
        let mut app = App::new();
        app.init_resource::<MapView>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, toggle);
        let car = GlobalTransform::from_xyz(-2650.0, 300.0, -1780.0);
        app.world_mut().spawn((Camera3d::default(), car));
        let open = |app: &mut App| {
            for _ in 0..2 {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.release(KeyCode::KeyM);
                keys.press(KeyCode::KeyM);
                app.update();
                if app.world().resource::<MapView>().open {
                    break;
                }
            }
            app.world().resource::<MapView>().center
        };
        assert_eq!(open(&mut app), Vec2::new(-2650.0, -1780.0));
        app.world_mut().resource_mut::<MapView>().forget_map();
        assert_eq!(open(&mut app), Vec2::new(-2650.0, -1780.0));
    }

    /// An arrow pressed once moves the open map every frame until it's let go (the key's repeats
    /// come late and slowly), and the driving never sees it.
    #[test]
    fn a_held_arrow_keeps_moving_the_map() {
        let mut app = App::new();
        app.add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<MapView>()
            .add_systems(PreUpdate, (keyboard_input_system, take_arrows).chain());
        let send = |app: &mut App, state| {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::ArrowRight,
                logical_key: Key::ArrowRight,
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        };
        let arrows = |app: &mut App| {
            app.update();
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            let driven = keys.pressed(KeyCode::ArrowRight);
            (app.world().resource::<MapView>().arrows, driven)
        };
        // Held as the map opens, it steers until then and moves the map from then on.
        send(&mut app, ButtonState::Pressed);
        assert_eq!(arrows(&mut app), (Vec2::ZERO, true));
        app.world_mut().resource_mut::<MapView>().open = true;
        for _ in 0..30 {
            assert_eq!(arrows(&mut app), (Vec2::X, false));
        }
        send(&mut app, ButtonState::Released);
        assert_eq!(arrows(&mut app), (Vec2::ZERO, false));
        // The window left with the key down: its release goes elsewhere.
        send(&mut app, ButtonState::Pressed);
        assert_eq!(arrows(&mut app), (Vec2::X, false));
        app.world_mut().write_message(KeyboardFocusLost);
        assert_eq!(arrows(&mut app), (Vec2::ZERO, false));
    }

    /// A pixel's colour from its byte (as a streamed map's layer carries it) is the one
    /// worked out from the ground there: all over Gerach, every 7th pixel.
    #[test]
    fn the_ground_images_bytes_give_its_colours() {
        let terrain = Terrain::baked();
        let [w, h] = image_size(&terrain);
        let mut checked = 0;
        for k in (0..w * h).step_by(7) {
            let (px, py) = (k % w, k / w);
            let p = (Vec2::new(px as f32, py as f32) + 0.5) * PIXEL + terrain.bounds().0;
            let direct = if terrain.has(p.x, p.y) {
                let up = terrain.land(p.x, p.y).1.y;
                color32(terrain::ground_color(terrain.land_class(p.x, p.y), up, k))
            } else {
                Color32::TRANSPARENT
            };
            assert_eq!(pixel_color(image_byte(&terrain, px, py), k), direct);
            checked += 1;
        }
        assert!(checked > 100_000);
    }

    /// Prints what drawing the map's land costs a frame on a streamed Gerach (the game's
    /// input: the layer, no group here) on a 1920 × 1080 screen, the whole map, a mid zoom
    /// and close in on the village (`paint_land`), and what the minimap does, the largest, in
    /// Baunach and at a motorway junction as in a village and at speed: painting, then egui's
    /// tessellation, the shapes' points and the meshes' vertices. Run it alone:
    /// `cargo test --profile release-dev map_view_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn map_view_cost() {
        let terrain = crate::terrain::stream::tests::streamed(|_| false);
        let ctx = egui::Context::default();
        let mut view = MapView::default();
        let mut image = GroundImage::new(&terrain);
        image.advance(&terrain, Duration::MAX);
        let start = std::time::Instant::now();
        let mut roads = Simplified::new();
        roads.advance(&terrain.roads, Duration::MAX);
        let source: usize = terrain.roads.iter().map(|r| r.points.len()).sum();
        println!(
            "roads simplified in {:.1} ms: {source} points, at {TOLERANCES:?} m {:?}",
            start.elapsed().as_secs_f64() * 1000.0,
            roads.levels.each_ref().map(|(points, _)| points.len()),
        );
        let start = std::time::Instant::now();
        let mut near = Near::new(&terrain);
        near.advance(&terrain, &roads, Duration::MAX);
        println!(
            "the minimap's grid in {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
        view.layers = Some(Layers::new(&ctx, &terrain, image, roads, near));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let (lo, hi) = terrain.bounds();
        let fit = ((hi.x - lo.x) / screen.width()).max((hi.y - lo.y) / screen.height()) * 1.05;
        let village = Vec2::new(-2650.0, -1780.0);
        let baunach = Vec2::new(645.0, 2572.0);
        let junction = Vec2::new(2520.0, 4180.0);
        let frame = |paint: &mut dyn FnMut(&egui::Painter)| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let start = std::time::Instant::now();
            let output = ctx.run_ui(raw, |ui| {
                let painter =
                    egui::Painter::new(ui.ctx().clone(), egui::LayerId::background(), screen);
                paint(&painter);
            });
            let painted = start.elapsed().as_secs_f64();
            let points: usize = (output.shapes.iter())
                .map(|s| match &s.shape {
                    Shape::Path(path) => path.points.len(),
                    _ => 0,
                })
                .sum();
            let start = std::time::Instant::now();
            let meshes = ctx.tessellate(output.shapes, output.pixels_per_point);
            let tessellated = start.elapsed().as_secs_f64();
            let vertices: usize = (meshes.iter())
                .map(|m| match &m.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                    _ => 0,
                })
                .sum();
            (painted, tessellated, points, vertices)
        };
        let measure = |what: &str, scale: f32, paint: &mut dyn FnMut(&egui::Painter)| {
            // (The first ones warm up.)
            let runs: Vec<_> = (0..60).map(|_| frame(paint)).skip(10).collect();
            let of = |f: fn(&(f64, f64, usize, usize)) -> f64| {
                let mut took: Vec<f64> = runs.iter().map(|run| f(run) * 1000.0).collect();
                took.sort_by(f64::total_cmp);
                format!("{:>6.3} (median {:>6.3})", took[0], took[took.len() / 2])
            };
            let (_, _, points, vertices) = runs[0];
            println!(
                "{what:<26} {scale:>6.2} m/pt: paint {} ms, tessellate {} ms, \
                 {points} points, {vertices} vertices",
                of(|r| r.0),
                of(|r| r.1),
            );
        };
        for (what, center, scale) in [
            ("the whole map", (lo + hi) / 2.0, fit),
            ("mid zoom", village, 8.0),
            ("close in", village, 1.0),
        ] {
            measure(what, scale, &mut |painter| {
                view.paint_land(painter, &terrain, screen, center, scale);
            });
        }
        measure("nothing", 0.0, &mut |_| ());
        let mut follow = minimap::Follow::default();
        let none = MapLines::default();
        // (The busiest place there is, a kilometre apart, at the farthest zoom.)
        let mut busiest = (0, Vec2::ZERO);
        for y in (0..)
            .map(|k| lo.y + k as f32 * 1000.0)
            .take_while(|y| *y < hi.y)
        {
            for x in (0..)
                .map(|k| lo.x + k as f32 * 1000.0)
                .take_while(|x| *x < hi.x)
            {
                let at = Vec2::new(x, y);
                let (_, _, points, _) = frame(&mut |painter| {
                    minimap::paint_round(painter, &view, &terrain, (at, 5.0), &none, &mut follow);
                });
                if points > busiest.0 {
                    busiest = (points, at);
                }
            }
        }
        for (what, center) in [
            ("minimap, Baunach", baunach),
            ("minimap, motorway junction", junction),
            ("minimap, the busiest place", busiest.1),
        ] {
            for scale in [1.0, 4.0, 5.0] {
                let at = (center, scale);
                measure(what, scale, &mut |painter| {
                    minimap::paint_round(painter, &view, &terrain, at, &none, &mut follow);
                });
                // With a way across the map through there.
                let mut way = directions::tests::way_through(center);
                measure("  and directions", scale, &mut |painter| {
                    way.next();
                    minimap::paint_round(painter, &view, &terrain, at, &way.lines, &mut follow);
                });
            }
        }
    }

    /// A long line's points come run by run, only those near what's shown, and what lies before
    /// where it begins not at all; put back it has it all again.
    #[test]
    fn a_line_shows_what_is_near_from_where_it_begins() {
        let points: Vec<Vec2> = (0..100).map(|i| Vec2::new(i as f32 * 10.0, 0.0)).collect();
        let mut line = MapLine::new(points.clone(), [0; 3], 1.0);
        let runs = |line: &MapLine, from: f32, to: f32| -> Vec<Vec<Vec2>> {
            let around = (Vec2::new(from, -5.0), Vec2::new(to, 5.0));
            line.runs(around).map(<[Vec2]>::to_vec).collect()
        };
        assert_eq!(runs(&line, -10.0, 2000.0), std::slice::from_ref(&points));
        let some = runs(&line, 400.0, 420.0);
        assert_eq!(some.len(), 1);
        assert!(some[0].contains(&points[40]) && some[0].len() <= 2 * BOXED + 1);
        assert!(runs(&line, 1000.0, 2000.0).is_empty());

        let at = Vec2::new(455.0, 0.0);
        line.begin(45, at);
        let rest = runs(&line, -10.0, 2000.0);
        assert_eq!(rest.len(), 1);
        assert_eq!((rest[0][0], rest[0][1]), (at, points[46]));
        assert_eq!(rest[0].last(), points.last());
        assert!(runs(&line, 0.0, 200.0).is_empty(), "driven");
        line.begin(0, points[0]);
        assert_eq!(runs(&line, -10.0, 2000.0), [points]);
        assert!(runs(&MapLine::new(Vec::new(), [0; 3], 1.0), -1.0, 1.0).is_empty());
    }

    /// The help line names what the profile in use has bound: the Xbox controller's A closes the
    /// map and its shoulder buttons zoom; where a destination can be set, what sets it.
    #[test]
    fn the_help_line_goes_by_the_bindings() {
        let said =
            |device, profile: Option<&Profile>| help(device, profile, KeyCode::KeyM, None, "");
        assert_eq!(
            said(Device::Pad, Some(&Profile::xbox())),
            "D-pad: move    RightTrigger LeftTrigger: zoom    South: close"
        );
        let set = |device, profile: &Profile| {
            help(
                device,
                Some(profile),
                KeyCode::KeyM,
                Some("set destination"),
                "",
            )
        };
        let (xbox, keys) = (Profile::xbox(), Profile::keyboard());
        assert_eq!(
            set(Device::Pad, &xbox),
            "D-pad: move    RightTrigger LeftTrigger: zoom    Select: set destination    \
             South: close"
        );
        assert!(set(Device::Mouse, &keys).contains("Click or G: set destination"));
        assert!(!set(Device::Pad, &Profile::default()).contains("destination"));
        let usual = "Drag or arrows: move    Scroll or + -: zoom    M / Esc: close";
        assert_eq!(said(Device::Mouse, Some(&Profile::keyboard())), usual);
        assert_eq!(said(Device::Mouse, None), usual);
        let mut own = Profile::keyboard();
        let binding = |key| crate::input::Binding::key(key);
        own.bind(Action::MapClose, binding(KeyCode::KeyX));
        own.bind(Action::MapZoomIn, binding(KeyCode::KeyU));
        own.unbind(Action::MapZoomOut);
        assert_eq!(
            said(Device::Keyboard, Some(&own)),
            "Drag or arrows: move    Scroll or U: zoom    X / Esc: close"
        );
        assert_eq!(
            said(Device::Wheel, Some(&Profile::default())),
            "Menu buttons: move"
        );
    }
}
