//! The minimap: the map round the car we look at (ours, or the one we watch), small, in the bottom
//! left corner while driving. It draws the map's own layers and lists (`MapView`, `MapMarks`,
//! `MapLines`, `MapCars`), without labels: of the roads and houses only those near, found in a grid
//! (`near::Near`), so a frame costs about the same wherever one is. The direction of travel is up
//! (`Minimap::Turning`: the car's heading, eased by `Up`) or north; the zoom follows the speed.

use std::f32::consts::{PI, TAU};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Shape, Stroke, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::near::{LEVELS, Piece};
use super::{
    BACKGROUND, Directions, HOUSE, HOUSES_BELOW, Layers, MapCar, MapCars, MapLines, MapMarks,
    MapTargets, MapView, OFF_BY, PANEL, TEXT, TOLERANCES, arrow, cut_line,
};
use crate::car::{Away, Car};
use crate::dyno::DynoView;
use crate::menu::Display;
use crate::menu::nav::MenuFocus;
use crate::net::client::RemoteCar;
use crate::terrain::Terrain;

/// Its height for its width, and at most how much of the screen's height it takes (on a small
/// window, or with large menus, the event's bar and the chat keep their room).
const HEIGHT: f32 = 0.86;
const MOST_DOWN: f32 = 0.35;
/// What a marker offers in the bottom middle (`shops::offer`) reaches about this far each side
/// and starts this far up (points): the minimap stays beside it or, where that leaves it too
/// small, under it.
const OFFER: egui::Vec2 = vec2(270.0, 150.0);
/// Its gap to the window's edges, its corners' radius, and the frame round it (points).
const GAP: f32 = 14.0;
const CORNER: f32 = 14.0;
const FRAME: f32 = 3.0;
const FRAME_COLOR: Color32 = Color32::from_rgb(20, 22, 27);
/// Where the car is, down from the top (a share of the height), with the direction of travel up.
const CAR_DOWN: f32 = 0.68;
/// How far ahead of the car it shows (m) up to a village's speed and from a motorway's (m/s).
const AHEAD: (f32, f32) = (200.0, 800.0);
const SPEEDS: (f32, f32) = (55.0 / 3.6, 130.0 / 3.6);
/// How slowly the zoom follows the speed (the time constant, s).
const ZOOM_LAG: f32 = 2.5;
/// How quickly it turns after the car (1/s: critically damped, so it starts and stops softly), and
/// the fastest (rad/s): above a hairpin's, so only a spinning car leaves it behind.
const TURN_RATE: f32 = 6.0;
const FASTEST_TURN: f32 = 1.8;
/// A car farther than this from where it was a frame ago was put there (m): no easing then.
const JUMP: f32 = 200.0;
/// Houses fade out over this last share of the zoom they're drawn at.
const HOUSES_FADE: f32 = 0.2;
/// The sizes of our car, of others, and of a mark's dot for its size on the map (points).
const OURS: f32 = 10.0;
const OTHERS: f32 = 6.5;
const MARKS: f32 = 0.7;
/// How far the destination is stands above it, this high (points).
const FAR: f32 = 24.0;
/// The size of an arrow at the edge.
const POINTER: f32 = 9.0;
/// The one of `MapCars` within this of the watched car is that one (m).
const SAME_CAR: f32 = 40.0;

pub struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Room>().add_systems(
            EguiPrimaryContextPass,
            show.after(super::prepare).in_set(ShowMinimap),
        );
    }
}

/// The minimap's drawing (what stands above it comes after: `Room`).
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ShowMinimap;

/// How the minimap is turned, if it's shown (a display setting).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Minimap {
    Off,
    /// The direction of travel up.
    #[default]
    Turning,
    NorthUp,
}

impl Minimap {
    pub const ALL: [Self; 3] = [Self::Off, Self::Turning, Self::NorthUp];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Turning => "Turning",
            Self::NorthUp => "North up",
        }
    }

    /// Its word in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Turning => "turning",
            Self::NorthUp => "north",
        }
    }
}

/// How big the minimap is (a display setting).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MinimapSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl MinimapSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn name(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    /// Its word in the settings file.
    pub fn code(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Its width (points).
    fn width(self) -> f32 {
        match self {
            Self::Small => 170.0,
            Self::Medium => 220.0,
            Self::Large => 280.0,
        }
    }
}

/// How much of the screen's bottom left corner the minimap has, up from the bottom (points; 0: it
/// isn't shown): what else is there (the chat) stands above it.
#[derive(Resource, Default)]
pub struct Room(pub f32);

/// Where it is on a `screen`: in the bottom left corner.
fn place(screen: Rect, size: MinimapSize) -> Rect {
    let beside = screen.width() / 2.0 - OFFER.x - GAP - FRAME;
    let under = (OFFER.y - GAP - 2.0 * FRAME) / HEIGHT;
    let width = (size.width())
        .min(beside.max(under))
        .min(screen.height() * MOST_DOWN / HEIGHT);
    let corner = screen.left_bottom() + vec2(GAP, -GAP);
    Rect::from_two_pos(corner, corner + vec2(width, -width * HEIGHT))
}

/// How far ahead it shows at `speed` (m/s), unhurried: even steps of speed zoom out by even
/// factors.
fn ahead_at(speed: f32) -> f32 {
    let t = ((speed - SPEEDS.0) / (SPEEDS.1 - SPEEDS.0)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    AHEAD.0 * (AHEAD.1 / AHEAD.0).powf(t)
}

/// The yaw (`car::heading`) that's up, easing after the car's heading: not the way it moves, so
/// reversing and standing don't turn it, and a car sliding or spinning turns it no faster than
/// `FASTEST_TURN`.
#[derive(Clone, Copy, Debug, Default)]
struct Up {
    yaw: f32,
    /// How fast it turns (rad/s).
    rate: f32,
}

impl Up {
    /// `dt` later, the car heading `heading`.
    fn follow(&mut self, heading: f32, dt: f32) {
        // How far it's off, the short way round; a critically damped spring's exact step.
        let off = (self.yaw - heading + PI).rem_euclid(TAU) - PI;
        let pull = (self.rate + TURN_RATE * off) * dt;
        let fade = (-TURN_RATE * dt).exp();
        self.rate = (self.rate - TURN_RATE * pull) * fade;
        let turn = (off + pull) * fade - off;
        let most = FASTEST_TURN * dt;
        self.yaw = (self.yaw + turn.clamp(-most, most)).rem_euclid(TAU);
        self.rate = self.rate.clamp(-FASTEST_TURN, FASTEST_TURN);
    }
}

/// What the minimap keeps from frame to frame.
#[derive(Default)]
pub(super) struct Follow {
    /// The car it's round and where that was, while it's shown.
    car: Option<(Entity, Vec2)>,
    up: Up,
    /// The logarithm of how far ahead it shows (m).
    ahead: f32,
    scratch: Scratch,
}

impl Follow {
    /// `dt` later with `car` at `at` heading `heading` at `speed`: eased from where it was, or at
    /// once for another car or one put somewhere else.
    fn follow(&mut self, car: Entity, at: Vec2, heading: f32, speed: f32, dt: f32) {
        let ahead = ahead_at(speed).ln();
        let same = (self.car).is_some_and(|(was, there)| was == car && there.distance(at) < JUMP);
        self.car = Some((car, at));
        if same {
            self.up.follow(heading, dt);
            self.ahead += (ahead - self.ahead) * (1.0 - (-dt / ZOOM_LAG).exp());
        } else {
            self.up = Up {
                yaw: heading,
                rate: 0.0,
            };
            self.ahead = ahead;
        }
    }
}

/// Lists filled anew every frame, kept for their memory.
#[derive(Default)]
struct Scratch {
    pieces: Vec<Piece>,
    houses: Vec<u32>,
}

/// How the map lies on the screen: `center` (a map point) at `pivot`, turned so the map's
/// direction `up` (a unit vector) is up, at `scale` metres a point.
#[derive(Clone, Copy, Debug)]
struct Lie {
    pivot: Pos2,
    center: Vec2,
    up: Vec2,
    scale: f32,
}

impl Lie {
    /// A direction on the map as it is on the screen (x right, y down).
    fn turned(&self, d: Vec2) -> Vec2 {
        Vec2::new(-d.x * self.up.y + d.y * self.up.x, -d.dot(self.up))
    }

    fn to_screen(self, p: Vec2) -> Pos2 {
        let d = self.turned(p - self.center) / self.scale;
        self.pivot + vec2(d.x, d.y)
    }

    fn to_map(self, at: Pos2) -> Vec2 {
        let d = (at - self.pivot) * self.scale;
        self.center + Vec2::new(-self.up.y, self.up.x) * d.x - self.up * d.y
    }

    /// The box on the map that has all of `rect` in it.
    fn covers(self, rect: Rect) -> (Vec2, Vec2) {
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ]
        .map(|corner| self.to_map(corner));
        let [first, rest @ ..] = corners;
        (rest.iter()).fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }
}

/// A side of the window: inside where `p · out` is at most `at`.
#[derive(Clone, Copy, Debug)]
struct Side {
    out: egui::Vec2,
    at: f32,
    corner: bool,
}

impl Side {
    /// How far `p` is outside.
    fn past(&self, p: Pos2) -> f32 {
        p.to_vec2().dot(self.out) - self.at
    }
}

/// How many sides a rounded corner is cut with.
const PER_CORNER: usize = 3;

/// The minimap's window: a rectangle with rounded corners, as the straight sides round it, since
/// egui clips only to rectangles.
#[derive(Clone, Copy, Debug)]
struct Window {
    sides: [Side; 4 * (1 + PER_CORNER)],
    /// The rectangle of the straight ones.
    around: Rect,
}

impl Window {
    fn new(rect: Rect, radius: f32) -> Self {
        let inner = rect.shrink(radius);
        let corners = [
            inner.right_bottom(),
            inner.left_bottom(),
            inner.left_top(),
            inner.right_top(),
        ];
        let sides = std::array::from_fn(|i| {
            let (quarter, k) = (i / (1 + PER_CORNER), i % (1 + PER_CORNER));
            // From straight right clockwise, a rectangle's side (0) and then its corner's.
            let angle = quarter as f32 * PI / 2.0
                + if k == 0 {
                    0.0
                } else {
                    (k as f32 - 0.5) / PER_CORNER as f32 * PI / 2.0
                };
            let out = egui::Vec2::angled(angle);
            Side {
                out,
                at: corners[quarter].to_vec2().dot(out) + radius,
                corner: k > 0,
            }
        });
        Self {
            sides,
            around: rect,
        }
    }

    /// For drawing lines `half` wide each side: their middles are let past the sides (the rectangle
    /// egui clips to cuts them there), and cut `half` before the corners, so none sticks out.
    fn for_line(mut self, half: f32) -> Self {
        for side in &mut self.sides {
            side.at += if side.corner { -half } else { half };
        }
        self.around = self.around.expand(half);
        self
    }

    fn shrunk(mut self, by: f32) -> Self {
        for side in &mut self.sides {
            side.at -= by;
        }
        self.around = self.around.shrink(by);
        self
    }

    fn holds(&self, p: Pos2) -> bool {
        self.sides.iter().all(|side| side.past(p) <= 0.0)
    }

    /// The part of the stretch from `a` to `b` inside.
    fn cut(&self, a: Pos2, b: Pos2) -> Option<(Pos2, Pos2)> {
        // (Most of what the grid finds is past one of the straight sides.)
        if !self.around.intersects(Rect::from_two_pos(a, b)) {
            return None;
        }
        let (mut from, mut to) = (0.0f32, 1.0f32);
        for side in &self.sides {
            let (pa, pb) = (side.past(a), side.past(b));
            if pa > 0.0 && pb > 0.0 {
                return None;
            }
            if pa > 0.0 {
                from = from.max(pa / (pa - pb));
            } else if pb > 0.0 {
                to = to.min(pa / (pa - pb));
            }
        }
        let at = |t: f32| a + (b - a) * t;
        let start = if from == 0.0 { a } else { at(from) };
        let end = if to == 1.0 { b } else { at(to) };
        (from < to).then_some((start, end))
    }

    /// Where the way from `p` (inside) along `way` (a unit vector) leaves it.
    fn edge(&self, p: Pos2, way: egui::Vec2) -> Pos2 {
        let far = (self.sides.iter())
            .filter(|side| way.dot(side.out) > 1e-6)
            .map(|side| -side.past(p) / way.dot(side.out))
            .fold(f32::INFINITY, f32::min);
        p + way * far.clamp(0.0, 1e6)
    }
}

/// The convex polygon `points` cut to the inside of all `sides`.
fn cut_convex(mut points: Vec<Pos2>, sides: impl IntoIterator<Item = Side>) -> Vec<Pos2> {
    let mut kept = Vec::with_capacity(points.len() + 8);
    for side in sides {
        kept.clear();
        for (i, &b) in points.iter().enumerate() {
            let a = points[(i + points.len() - 1) % points.len()];
            let (pa, pb) = (side.past(a), side.past(b));
            if (pa > 0.0) != (pb > 0.0) {
                kept.push(a + (b - a) * (pa / (pa - pb)));
            }
            if pb <= 0.0 {
                kept.push(b);
            }
        }
        std::mem::swap(&mut points, &mut kept);
    }
    points
}

/// What's drawn on it besides the land, and the car it's round.
struct Shown<'a> {
    marks: &'a MapMarks,
    lines: &'a MapLines,
    cars: &'a [MapCar],
    targets: &'a MapTargets,
    /// The car we watch, found among `cars`.
    watched: Option<usize>,
    /// Our car's nose (map) and paint, or the watched one's.
    forward: Vec2,
    color: Color,
}

/// Paints the minimap in `rect` with the map lying as `lie` says.
fn paint(
    painter: &egui::Painter,
    (layers, terrain): (&Layers, &Terrain),
    (rect, lie): (Rect, Lie),
    shown: &Shown,
    scratch: &mut Scratch,
) {
    let outer = rect.expand(FRAME);
    let painter = &painter.with_clip_rect(outer);
    // (Drawn to the frame's middle, which covers the edge.)
    let window = Window::new(rect.expand(FRAME / 2.0), CORNER + FRAME / 2.0);
    let edge = Window::new(outer, CORNER + FRAME);
    painter.rect_filled(rect.expand(1.0), CORNER + 1.0, BACKGROUND);
    ground(painter, layers, terrain, (rect, lie), &window);

    let scale = lie.scale;
    let level = (TOLERANCES[..LEVELS].iter())
        .rposition(|&t| t <= OFF_BY * scale)
        .unwrap_or(0);
    let near = &layers.near;
    let around = lie.covers(outer);
    near.roads(level, around, &mut scratch.pieces);
    let mut drawn = Vec::new();
    for piece in &scratch.pieces {
        let r = near.order[piece.rank as usize] as usize;
        let stroke = layers.stroke(&terrain.roads[r], scale);
        let points = &layers.roads.road(level, r)[piece.from as usize..=piece.to as usize];
        let window = edge.for_line(stroke.width / 2.0);
        let to_screen = |p| lie.to_screen(p);
        cut_line(
            &mut drawn,
            points,
            to_screen,
            |a, b| window.cut(a, b),
            stroke,
        );
    }

    let houses = ((HOUSES_BELOW - scale) / (HOUSES_BELOW * HOUSES_FADE)).clamp(0.0, 1.0);
    if houses > 0.0 {
        near.houses(around, &mut scratch.houses);
        let color = HOUSE.gamma_multiply(houses);
        for &i in &scratch.houses {
            let corners = near.houses[i as usize].map(|p| lie.to_screen(p));
            if !Rect::from_points(&corners).intersects(outer) {
                continue;
            }
            let points = if corners.iter().all(|&p| window.holds(p)) {
                corners.to_vec()
            } else {
                cut_convex(corners.to_vec(), window.sides)
            };
            if points.len() > 2 {
                drawn.push(Shape::convex_polygon(points, color, Stroke::NONE));
            }
        }
    }

    for line in shown.lines.0.values().flatten() {
        let to_screen = |p| lie.to_screen(p);
        line.draw(&mut drawn, around, to_screen, |stroke| {
            let window = edge.for_line(stroke.width / 2.0);
            move |a, b| window.cut(a, b)
        });
    }
    painter.extend(drawn);
    for mark in shown.marks.iter() {
        let (at, radius) = (lie.to_screen(mark.at), mark.radius * MARKS);
        if window.shrunk(radius).holds(at) {
            let [r, g, b] = mark.color;
            let color = Color32::from_rgb(r, g, b);
            painter.circle(at, radius, color, Stroke::new(1.0, Color32::BLACK));
        }
    }
    let inside = window.shrunk(OTHERS);
    for (i, car) in shown.cars.iter().enumerate() {
        let at = lie.to_screen(car.at);
        if shown.watched != Some(i) && inside.holds(at) {
            let forward = lie.turned(car.forward);
            arrow(painter, at, forward, OTHERS, car.color, Color32::BLACK);
        }
    }

    painter.rect_stroke(
        rect,
        CORNER,
        Stroke::new(FRAME, FRAME_COLOR),
        egui::StrokeKind::Outside,
    );
    north(painter, &window, lie);
    for target in shown.targets.0.values().flatten() {
        if let Some((at, way)) = pointing(&window, lie, target.at) {
            let [r, g, b] = target.color;
            let color = Color::srgb_u8(r, g, b);
            arrow(painter, at, way, POINTER, color, Color32::BLACK);
        }
    }
    // (On a dark one, to stand out from any ground in any paint.)
    let forward = lie.turned(shown.forward);
    let (dark, size) = (Color::BLACK, OURS + 2.5);
    arrow(painter, lie.pivot, forward, size, dark, Color32::BLACK);
    arrow(
        painter,
        lie.pivot,
        forward,
        OURS,
        shown.color,
        Color32::WHITE,
    );
}

/// The map's ground image, as far as it reaches.
fn ground(
    painter: &egui::Painter,
    layers: &Layers,
    terrain: &Terrain,
    (rect, lie): (Rect, Lie),
    window: &Window,
) {
    let (lo, hi) = terrain.bounds();
    let (x, y) = (lie.turned(Vec2::X), lie.turned(Vec2::Y));
    let (x, y) = (vec2(x.x, x.y), vec2(y.x, y.y));
    let side = |out: egui::Vec2, p: Vec2| Side {
        out,
        at: lie.to_screen(p).to_vec2().dot(out),
        corner: false,
    };
    let map = [side(x, hi), side(y, hi), side(-x, lo), side(-y, lo)];
    let rect = rect.expand(FRAME);
    let corners = vec![
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let points = cut_convex(corners, window.sides.into_iter().chain(map));
    let mut mesh = egui::Mesh::with_texture(layers.ground.id());
    mesh.vertices.extend(points.iter().map(|&pos| {
        let uv = (lie.to_map(pos) - lo) / (hi - lo);
        egui::epaint::Vertex {
            pos,
            uv: Pos2::new(uv.x, uv.y),
            color: Color32::WHITE,
        }
    }));
    for i in 2..points.len() as u32 {
        mesh.add_triangle(0, i - 1, i);
    }
    painter.add(mesh);
}

/// The arrow at the window's edge to `target` (a map point): where its middle is and which way it
/// points, both on the way there from the car. None in view: its mark is there.
fn pointing(window: &Window, lie: Lie, target: Vec2) -> Option<(Pos2, Vec2)> {
    let inside = window.shrunk(POINTER + 2.0);
    if inside.holds(lie.to_screen(target)) {
        return None;
    }
    let way = lie.turned(target - lie.center).try_normalize()?;
    Some((inside.edge(lie.pivot, vec2(way.x, way.y)), way))
}

/// A small "N" at the edge, where north is.
fn north(painter: &egui::Painter, window: &Window, lie: Lie) {
    const RADIUS: f32 = 8.0;
    let way = lie.turned(Vec2::NEG_Y);
    let at = window
        .shrunk(RADIUS + 3.0)
        .edge(lie.pivot, vec2(way.x, way.y));
    painter.circle_filled(at, RADIUS, FRAME_COLOR);
    let font = FontId::proportional(11.0);
    painter.text(at, Align2::CENTER_CENTER, "N", font, TEXT);
}

/// What hides the minimap: the map, a menu, a shop's scene, the dyno's room.
#[derive(SystemParam)]
struct Hiding<'w> {
    focus: Option<Res<'w, MenuFocus>>,
    away: Option<Res<'w, Away>>,
    dyno: Option<Res<'w, DynoView>>,
}

impl Hiding<'_> {
    fn hides(&self, view: &MapView) -> bool {
        view.open
            || self.focus.as_ref().is_some_and(|focus| focus.active)
            || self.away.as_ref().is_some_and(|away| away.0)
            || (self.dyno.as_ref()).is_some_and(|dyno| dyno.on_rollers().is_some())
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    (mut contexts, time): (EguiContexts, Res<Time>),
    (view, terrain): (Res<MapView>, Res<Terrain>),
    (display, hiding): (Res<Display>, Hiding),
    (ours, watched, others): (
        Query<(Entity, &Car, &Transform)>,
        Res<crate::camera::Watched>,
        Query<(&RemoteCar, &Transform)>,
    ),
    (marks, lines): (Res<MapMarks>, Res<MapLines>),
    (cars, targets): (Res<MapCars>, Res<MapTargets>),
    directions: Option<Res<Directions>>,
    (mut room, mut follow): (ResMut<Room>, Local<Follow>),
) -> Result {
    // Where the car is drawn: at the frame's time (`car::Ahead`).
    let watching = (watched.0).and_then(|entity| others.get(entity).ok().zip(Some(entity)));
    let car = match watching {
        Some(((car, drawn), entity)) => {
            let speed = car.latest().map_or(0.0, |state| state.velocity.length());
            Some((entity, drawn, speed, Color::WHITE))
        }
        None => (ours.single().ok()).map(|(entity, car, drawn)| {
            let speed = car.body.velocity.length();
            (entity, drawn, speed, car.setup.color)
        }),
    };
    let wanted = display.minimap != Minimap::Off && !hiding.hides(&view);
    let (Some((entity, drawn, speed, color)), Some(layers), true) =
        (car, view.layers.as_ref(), wanted)
    else {
        room.0 = 0.0;
        follow.car = None;
        return Ok(());
    };
    let at = drawn.translation.xz();
    let heading = crate::car::heading(drawn.rotation);
    follow.follow(entity, at, heading, speed, time.delta_secs().min(0.1));

    let ctx = contexts.ctx_mut()?;
    let rect = place(ctx.content_rect(), display.minimap_size);
    room.0 = ctx.content_rect().bottom() - rect.top() + FRAME;
    let toward = |yaw: f32| Vec2::new(-yaw.sin(), -yaw.cos());
    let (up, down) = match display.minimap {
        Minimap::NorthUp => (Vec2::NEG_Y, 0.5),
        _ => (toward(follow.up.yaw), CAR_DOWN),
    };
    let lie = Lie {
        pivot: Pos2::new(rect.center().x, rect.top() + rect.height() * down),
        center: at,
        up,
        scale: follow.ahead.exp() / (rect.height() * down),
    };
    // (The watched car is among the others the map shows: drawn once, in the middle, in its paint.)
    let same = (watching.is_some())
        .then(|| {
            (cars.0.iter().map(|car| car.at.distance(at)).enumerate())
                .filter(|&(_, off)| off < SAME_CAR)
                .min_by(|a, b| a.1.total_cmp(&b.1))
        })
        .flatten()
        .map(|(i, _)| i);
    let shown = Shown {
        marks: &marks,
        lines: &lines,
        cars: &cars.0,
        targets: &targets,
        watched: same,
        forward: toward(heading),
        color: same.map_or(color, |i| cars.0[i].color),
    };
    let layer = egui::LayerId::new(egui::Order::Background, egui::Id::new("minimap"));
    let painter = ctx.layer_painter(layer);
    paint(
        &painter,
        (layers, &terrain),
        (rect, lie),
        &shown,
        &mut follow.scratch,
    );
    if let Some((_, far)) = directions.as_deref().and_then(Directions::shown) {
        let galley = painter.layout_no_wrap(far.into(), FontId::proportional(15.0), TEXT);
        let size = vec2(galley.size().x + 16.0, FAR - 4.0);
        let corner = rect.left_top() - vec2(FRAME, FRAME + FAR);
        let panel = Rect::from_min_size(corner, size);
        painter.rect_filled(panel, 6.0, PANEL);
        let text = panel.center() - galley.size() / 2.0;
        painter.galley(text, galley, TEXT);
        room.0 += FAR;
    }
    Ok(())
}

/// Paints the largest minimap turned by 30° round `center` at `scale` metres a point
/// (`super::tests::map_view_cost`), with nothing on it but the land and `lines`.
#[cfg(test)]
pub(super) fn paint_round(
    painter: &egui::Painter,
    view: &MapView,
    terrain: &Terrain,
    (center, scale): (Vec2, f32),
    lines: &MapLines,
    follow: &mut Follow,
) {
    let layers = view.layers.as_ref().expect("built");
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
    let rect = place(screen, MinimapSize::Large);
    let lie = Lie {
        pivot: Pos2::new(rect.center().x, rect.top() + rect.height() * CAR_DOWN),
        center,
        up: Vec2::new(0.5, -0.75f32.sqrt()),
        scale,
    };
    let shown = Shown {
        marks: &MapMarks::default(),
        lines,
        cars: &[],
        targets: &MapTargets::default(),
        watched: None,
        forward: Vec2::X,
        color: Color::WHITE,
    };
    let of = (layers, terrain);
    paint(painter, of, (rect, lie), &shown, &mut follow.scratch);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 120.0;

    /// The angle between two yaws (rad).
    fn apart(a: f32, b: f32) -> f32 {
        ((a - b + PI).rem_euclid(TAU) - PI).abs()
    }

    /// Round a corner it turns after the car softly and gets there, the short way round across
    /// south too, the same however the frames come.
    #[test]
    fn it_turns_softly_after_the_car() {
        let corner = |dt: f32| {
            let mut up = Up {
                yaw: PI - 0.5,
                rate: 0.0,
            };
            let (mut most, mut steepest) = (0.0f32, 0.0f32);
            let steps = (4.0 / dt) as usize;
            for i in 0..steps {
                // A right angle in two seconds, past south (where the yaw jumps by a turn).
                let t = (i as f32 * dt / 2.0).min(1.0);
                let heading = (PI - 0.5 + t * PI / 2.0 + PI).rem_euclid(TAU) - PI;
                let was = up;
                up.follow(heading, dt);
                most = most.max(apart(up.yaw, was.yaw) / dt);
                steepest = steepest.max((up.rate - was.rate).abs() / dt);
            }
            (up.yaw, most, steepest)
        };
        let (yaw, most, steepest) = corner(DT);
        assert!(apart(yaw, PI - 0.5 + PI / 2.0) < 0.01, "{yaw}");
        assert!(most < 1.0, "no faster than the car, or hardly: {most}");
        assert!(steepest < 6.0, "no jerk: {steepest}");
        assert!(apart(corner(1.0 / 30.0).0, yaw) < 0.01);
    }

    /// Standing (its heading trembling), it's still; a car spinning on the spot, several turns in
    /// a few seconds, turns it no faster than `FASTEST_TURN` and hardly round.
    #[test]
    fn it_stays_calm_standing_and_spinning() {
        let mut up = Up::default();
        for i in 0..600 {
            up.follow(if i % 2 == 0 { 0.002 } else { -0.002 }, DT);
            assert!(apart(up.yaw, 0.0) < 0.001);
        }
        let mut up = Up::default();
        let (mut turned, mut most) = (0.0f32, 0.0f32);
        for i in 0..480 {
            let was = up.yaw;
            up.follow(i as f32 * DT * 9.0, DT);
            let step = (up.yaw - was + PI).rem_euclid(TAU) - PI;
            turned += step;
            most = most.max(step.abs() / DT);
        }
        assert!(most <= FASTEST_TURN * 1.01, "{most}");
        assert!(turned.abs() < TAU / 2.0, "{turned} rad of the car's 36");
    }

    /// Two hundred metres ahead in a village, eight hundred on the motorway, between them ever
    /// farther with speed; slowly after it.
    #[test]
    fn the_zoom_follows_the_speed_slowly() {
        assert_eq!(ahead_at(0.0), AHEAD.0);
        assert_eq!(ahead_at(50.0 / 3.6), AHEAD.0);
        assert!((ahead_at(130.0 / 3.6) - AHEAD.1).abs() < 0.1);
        assert!((ahead_at(90.0) - AHEAD.1).abs() < 0.1);
        assert!((0..60).all(|v| ahead_at(v as f32 + 1.0) >= ahead_at(v as f32)));

        let mut follow = Follow::default();
        let car = Entity::PLACEHOLDER;
        follow.follow(car, Vec2::ZERO, 0.0, 0.0, DT);
        assert!((follow.ahead.exp() - AHEAD.0).abs() < 0.1, "at once");
        // Full brakes or a crash: no frame zooms by more than a hundredth.
        for _ in 0..(20.0 / DT) as usize {
            let was = follow.ahead;
            follow.follow(car, Vec2::ZERO, 0.0, 40.0, DT);
            assert!((follow.ahead - was).abs() < 0.01);
        }
        assert!((follow.ahead.exp() - AHEAD.1).abs() < 2.0, "in the end");
        // Put somewhere else: turned and zoomed there at once.
        follow.follow(car, Vec2::splat(3000.0), 2.0, 0.0, DT);
        assert!((follow.ahead.exp() - AHEAD.0).abs() < 0.1);
        assert_eq!(follow.up.yaw, 2.0);
    }

    /// The way the car heads is up on the screen, right of it right, and the screen's points go
    /// back to the map's.
    #[test]
    fn the_heading_lies_up() {
        for yaw in [0.0, 0.7, PI / 2.0, 3.0, -2.0] {
            let ahead = (Quat::from_rotation_y(yaw) * Vec3::NEG_Z).xz();
            let right = (Quat::from_rotation_y(yaw) * Vec3::X).xz();
            let lie = Lie {
                pivot: Pos2::new(100.0, 200.0),
                center: Vec2::new(-2650.0, 1780.0),
                up: ahead,
                scale: 2.0,
            };
            let up = lie.to_screen(lie.center + ahead * 20.0);
            assert!((up - Pos2::new(100.0, 190.0)).length() < 1e-3, "{up}");
            let beside = lie.to_screen(lie.center + right * 20.0);
            assert!((beside - Pos2::new(110.0, 200.0)).length() < 1e-3);
            let p = Pos2::new(37.0, 251.0);
            assert!((lie.to_screen(lie.to_map(p)) - p).length() < 1e-3);
        }
    }

    /// Lines are cut at the window's rounded corners, polygons too, and the way to something
    /// outside leaves it on its edge.
    #[test]
    fn the_window_has_rounded_corners() {
        let rect = Rect::from_min_size(Pos2::new(14.0, 500.0), vec2(220.0, 190.0));
        let window = Window::new(rect, CORNER);
        assert!(window.holds(rect.center()));
        assert!(!window.holds(rect.left_top() + vec2(2.0, 2.0)));
        assert!(window.holds(rect.left_top() + vec2(CORNER, 1.0)));
        let inside = (rect.center(), rect.center() + vec2(30.0, 40.0));
        assert_eq!(window.cut(inside.0, inside.1), Some(inside));
        // Across a corner's tip: nothing of it; out through a corner: up to its round.
        let tip = rect.right_bottom();
        assert_eq!(window.cut(tip - vec2(4.0, 0.0), tip - vec2(0.0, 4.0)), None);
        let (_, end) = window.cut(rect.center(), tip + vec2(9.0, 9.0)).unwrap();
        let off = end.distance(tip - vec2(CORNER, CORNER));
        assert!((off - CORNER).abs() < 0.6, "{off}");

        let whole = vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        let cut = cut_convex(whole, window.sides);
        assert!(cut.len() >= 4 * (PER_CORNER + 1), "{}", cut.len());
        assert!(cut.iter().all(|&p| window.shrunk(-0.01).holds(p)));

        for k in 0..64 {
            let way = egui::Vec2::angled(k as f32 / 64.0 * TAU);
            let from = rect.center() + vec2(0.0, 30.0);
            let at = window.edge(from, way);
            assert!(window.shrunk(-0.01).holds(at) && !window.shrunk(0.01).holds(at));
            assert!((at - from).normalized().dot(way) > 0.9999);
        }
    }

    /// Something out of view is an arrow at the edge pointing there: behind the car at the bottom,
    /// on its right at the right, as far out as it may be; in view there's none.
    #[test]
    fn whats_out_of_view_is_an_arrow_at_the_edge() {
        let rect = Rect::from_min_size(Pos2::new(14.0, 500.0), vec2(220.0, 190.0));
        let window = Window::new(rect, CORNER);
        // Heading west, 2 m a point.
        let lie = Lie {
            pivot: rect.center() + vec2(0.0, 30.0),
            center: Vec2::new(500.0, -300.0),
            up: Vec2::NEG_X,
            scale: 2.0,
        };
        let to =
            |east: f32, south: f32| pointing(&window, lie, lie.center + Vec2::new(east, south));
        assert!(to(-100.0, 0.0).is_none(), "in view ahead");
        assert!(to(0.0, 0.0).is_none(), "under the car");
        let (at, way) = to(3000.0, 0.0).unwrap();
        assert!((way - Vec2::Y).length() < 1e-5, "behind: {way}");
        assert!((at.x - lie.pivot.x).abs() < 0.01);
        assert!((at.y - (rect.bottom() - POINTER - 2.0)).abs() < 0.01);
        // North is on its right.
        let (at, way) = to(0.0, -9000.0).unwrap();
        assert!((way - Vec2::X).length() < 1e-5, "{way}");
        assert!((at.x - (rect.right() - POINTER - 2.0)).abs() < 0.01);
        // Wherever it is, the arrow is whole in the window and on the way there.
        for k in 0..64 {
            let angle = k as f32 / 64.0 * TAU;
            let target = lie.center + Vec2::from_angle(angle) * 2000.0;
            let (at, way) = pointing(&window, lie, target).unwrap();
            assert!(window.shrunk(POINTER).holds(at));
            let there = (lie.to_screen(target) - at).normalized();
            assert!(there.dot(vec2(way.x, way.y)) > 0.9999);
        }
    }

    /// It keeps to its corner at every window size and size of the menus: clear of the gauges at the
    /// bottom right (all fitted), of what a marker offers in the bottom middle, and of the upper
    /// half, where the event's bar and the hints are.
    #[test]
    fn it_keeps_to_its_corner() {
        for (window, size) in [
            (Vec2::new(1280.0, 720.0), 1.0),
            (Vec2::new(1920.0, 1080.0), 1.0),
            (Vec2::new(1920.0, 1080.0), 1.5),
            (Vec2::new(1024.0, 768.0), 1.0),
            (Vec2::new(3440.0, 1440.0), 1.0),
            (Vec2::new(640.0, 360.0), 1.0),
        ] {
            let points = window / crate::menu::pixels_per_point(window, size);
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(points.x, points.y));
            for size in MinimapSize::ALL {
                let rect = place(screen, size).expand(FRAME);
                assert!(rect.width() > 145.0, "{rect} in {screen}");
                assert!(rect.right() < screen.right() - 500.0, "{rect} in {screen}");
                let beside = rect.right() <= screen.center().x - OFFER.x;
                let under = rect.top() > screen.bottom() - OFFER.y;
                assert!(beside || under, "{rect} in {screen}");
                assert!(rect.top() > screen.center().y, "{rect} in {screen}");
            }
        }
        let layout = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        assert_eq!(place(layout, MinimapSize::Medium).width(), 220.0);
    }
}
