//! A player's side of races and time trials: the question on a race's marker (time trial
//! or race), the lobby's window (route, laps, traffic, contact, resets; who's
//! in; the AI drivers, their cars and difficulty; the best times; the last results), the bar at the top while it runs (countdown,
//! lap, place, times, the next gate, wrong way), the gates and barriers on the road and
//! the route (and its barriers) on the map (M).

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::barriers::{BarrierParts, spawn_barrier};
use super::lobby::{EventState, elapsed, leave, you};
use super::race::{self, COUNTDOWN, Course, DIFFICULTIES, LAPS, Results, clock};
use super::round::{Action, Game, Outcome, Phase, Round};
use super::{EventKind, Events};
use crate::audio::effects::{Call, Effects};
use crate::car::Car;
use crate::map::{MapLine, MapLines, MapMark, MapMarks};
use crate::menu::kit::{self, Panel, Place};
use crate::net::Connection;
use crate::terrain::Terrain;

/// The gates' posts: how tall, how thick, how far past the road's edge (m); the banner's
/// height and depth.
const POST_HEIGHT: f32 = 5.0;
const POST_RADIUS: f32 = 0.2;
const POST_OUT: f32 = 1.0;
const BANNER: f32 = 0.7;
/// Gates shown ahead: the next and this many more.
const GATES_AHEAD: usize = 2;
/// Going against the course faster than this (m/s), for this long (s), is the wrong way.
const WRONG_SPEED: f32 = 3.0;
const WRONG_TIME: f64 = 1.5;
/// "Go!" stays this long after the countdown (s).
const GO_SHOWN: f64 = 1.5;
/// The next gate's words in the bar, and its arrow's size (points).
const GATE_TEXT: Color32 = Color32::from_rgb(80, 255, 80);
const ARROW: f32 = 26.0;
/// The route on the map: its colour, the next gate's.
const ROUTE_COLOR: [u8; 3] = [60, 200, 255];
const NEXT_COLOR: [u8; 3] = [80, 255, 80];
/// The barriers' marks on the map: colour, radius (screen points).
const BARRIER_COLOR: [u8; 3] = [230, 30, 30];
const BARRIER_MARK: f32 = 3.5;

pub struct RacingPlugin;

impl Plugin for RacingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GateLooks>()
            .init_resource::<BarrierLooks>()
            .add_systems(
                Update,
                (gates, barriers, map_route, wrong_way, countdown)
                    .after(super::lobby::follow)
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(EguiPrimaryContextPass, (choose, window));
    }
}

/// The gates on the road, for the course they're of.
#[derive(Resource, Default)]
struct GateLooks {
    /// The course's line (to notice another), and the gates' entities, a lap's.
    shown: Option<(Vec<Vec2>, Vec<Entity>)>,
    /// The banners' materials: the next gate's, the ones after, the finish.
    materials: Option<[Handle<StandardMaterial>; 3]>,
}

/// The barriers on the road, for the route they're of.
#[derive(Resource, Default)]
struct BarrierLooks {
    shown: Option<(Vec<race::Barrier>, Vec<Entity>)>,
    parts: Option<BarrierParts>,
}

/// A gate's banner (its posts are its children's siblings: the gate's entity is their
/// parent).
#[derive(Component)]
pub struct Banner;

/// What every gate's posts are made of.
pub struct GateParts {
    post: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

impl GateParts {
    pub fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        Self {
            post: meshes.add(Cylinder::new(POST_RADIUS, POST_HEIGHT)),
            material: materials.add(StandardMaterial {
                base_color: Color::srgb(0.9, 0.9, 0.9),
                ..default()
            }),
        }
    }
}

/// A gate on the road as a race shows it: two posts past the road's edges and a banner
/// across (`Banner`, in `banner`), standing on the higher side's ground. Its entity, the
/// posts' and banner's parent.
pub fn spawn_gate(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    terrain: &Terrain,
    parts: &GateParts,
    gate: &race::Gate,
    banner: &Handle<StandardMaterial>,
) -> Entity {
    let half = gate.width / 2.0 + POST_OUT;
    let side = Vec2::new(-gate.forward.y, gate.forward.x);
    let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
    let (left, right) = (gate.point - side * half, gate.point + side * half);
    let base = ground(left).max(ground(right));
    let mesh = meshes.add(Cuboid::new(2.0 * half, BANNER, 0.1));
    commands
        .spawn((
            Transform::from_xyz(gate.point.x, base, gate.point.y)
                .with_rotation(Quat::from_rotation_y(gate.yaw())),
            Visibility::default(),
        ))
        .with_children(|parent| {
            for x in [-half, half] {
                parent.spawn((
                    Mesh3d(parts.post.clone()),
                    MeshMaterial3d(parts.material.clone()),
                    Transform::from_xyz(x, POST_HEIGHT / 2.0, 0.0),
                ));
            }
            parent.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(banner.clone()),
                Transform::from_xyz(0.0, POST_HEIGHT - BANNER / 2.0, 0.0),
                NotShadowCaster,
                Banner,
            ));
        })
        .id()
}

/// Our place in the race under way: the round, how far we are, the course.
fn ours<'a>(
    connection: &Connection,
    state: &'a mut EventState,
) -> Option<(Round, usize, &'a Course)> {
    let you = you(connection)?;
    let round = connection.round.clone().filter(Round::running)?;
    let passed = (round.standing()?.racers.iter())
        .find(|r| r.player == you)
        .map_or(0, |racer| usize::from(racer.gates));
    let course = state.course(connection, &round)?;
    Some((round, passed, course))
}

/// Puts the course's gates on the road while a race runs (the next one and a couple
/// after it shown, the next one lit), and takes them off after.
#[allow(clippy::too_many_arguments)]
fn gates(
    mut commands: Commands,
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    mut looks: ResMut<GateLooks>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mut visibility: Query<&mut Visibility>,
    children: Query<&Children>,
    mut banners: Query<&mut MeshMaterial3d<StandardMaterial>, With<Banner>>,
) {
    let ours = ours(&connection, &mut state);
    let line = ours.as_ref().map(|(_, _, course)| &course.line);
    if looks.shown.as_ref().map(|(l, _)| l) != line {
        if let Some((_, entities)) = looks.shown.take() {
            for entity in entities {
                commands.entity(entity).despawn();
            }
        }
        if let Some((_, _, course)) = &ours {
            let [next, _, _] = looks
                .materials
                .get_or_insert_with(|| {
                    let mut glow = |r: u8, g: u8, b: u8, alpha: f32| {
                        let color = Color::srgb_u8(r, g, b);
                        materials.add(StandardMaterial {
                            base_color: color.with_alpha(alpha),
                            emissive: color.to_linear() * 1.5,
                            alpha_mode: AlphaMode::Blend,
                            unlit: true,
                            ..default()
                        })
                    };
                    [
                        glow(80, 255, 80, 0.85),
                        glow(255, 255, 255, 0.4),
                        glow(255, 210, 40, 0.9),
                    ]
                })
                .clone();
            let parts = GateParts::new(&mut meshes, &mut materials);
            let entities = (course.gates.iter())
                .map(|gate| {
                    let gate =
                        spawn_gate(&mut commands, &mut meshes, &terrain, &parts, gate, &next);
                    commands.entity(gate).insert(Visibility::Hidden);
                    gate
                })
                .collect();
            looks.shown = Some((course.line.clone(), entities));
        }
        return;
    }
    let (Some((_, passed, course)), Some((_, entities)), Some(materials)) =
        (&ours, &looks.shown, &looks.materials)
    else {
        return;
    };
    let n = entities.len();
    let total = course.total();
    for (i, &entity) in entities.iter().enumerate() {
        // How many gates ahead this one is (0: the next).
        let ahead = (i + n - passed % n) % n;
        let shown = ahead <= GATES_AHEAD && passed + ahead < total;
        if let Ok(mut v) = visibility.get_mut(entity) {
            let wanted = if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            v.set_if_neq(wanted);
        }
        let material = if passed + ahead + 1 == total {
            &materials[2]
        } else if ahead == 0 {
            &materials[0]
        } else {
            &materials[1]
        };
        for child in children.iter_descendants(entity) {
            if let Ok(mut banner) = banners.get_mut(child)
                && banner.0 != *material
            {
                banner.0 = material.clone();
            }
        }
    }
}

/// Puts the route's barriers on the road while our race (or time trial) runs, and takes
/// them off after.
#[allow(clippy::too_many_arguments)]
fn barriers(
    mut commands: Commands,
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    mut looks: ResMut<BarrierLooks>,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let wanted = ours(&connection, &mut state).and_then(|(round, _, _)| {
        let settings = round.game.race()?;
        let event = connection.events.get(usize::from(round.event))?;
        Some(&event.routes.get(usize::from(settings.route))?.barriers)
    });
    if looks.shown.as_ref().map(|(b, _)| b) == wanted {
        return;
    }
    if let Some((_, entities)) = looks.shown.take() {
        for entity in entities {
            commands.entity(entity).despawn();
        }
    }
    let Some(barriers) = wanted else {
        return;
    };
    let parts = (looks.parts).get_or_insert_with(|| BarrierParts::new(&mut images, &mut materials));
    let entities = (barriers.iter())
        .map(|barrier| spawn_barrier(&mut commands, &mut meshes, &terrain, parts, barrier))
        .collect();
    looks.shown = Some((barriers.clone(), entities));
}

/// The route on the map (M): the race's under way, or the one picked in the lobby; the
/// next gate a mark.
fn map_route(
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    mut lines: ResMut<MapLines>,
    mut marks: ResMut<MapMarks>,
) {
    let round = connection.round.clone();
    let route = round.as_ref().and_then(|round| {
        let settings = round.game.race()?;
        let event = connection.events.get(usize::from(round.event))?;
        event.routes.get(usize::from(settings.route))
    });
    let wanted: Vec<MapLine> = route
        .map(|route| MapLine {
            points: route.line.clone(),
            color: ROUTE_COLOR,
            width: 4.0,
        })
        .into_iter()
        .collect();
    let same = (lines.0.get("race")).is_some_and(|have| {
        have.len() == wanted.len() && have.iter().zip(&wanted).all(|(a, b)| a.points == b.points)
    });
    if !same {
        lines.0.insert("race", wanted);
        match route {
            Some(route) => {
                marks.0.insert("barriers", barrier_marks(&route.barriers));
            }
            None => {
                marks.0.remove("barriers");
            }
        }
    }
    let next = ours(&connection, &mut state).and_then(|(_, passed, course)| {
        (passed < course.total()).then(|| MapMark {
            at: course.next(passed).point,
            color: NEXT_COLOR,
            label: "Next gate".into(),
            label_below: f32::INFINITY,
            radius: crate::map::MARK_RADIUS,
        })
    });
    match next {
        Some(mark) => {
            marks.0.insert("race", vec![mark]);
        }
        None => {
            marks.0.remove("race");
        }
    }
}

/// A route's barriers on the map: small red marks, no labels.
pub fn barrier_marks(barriers: &[race::Barrier]) -> Vec<MapMark> {
    (barriers.iter())
        .map(|barrier| MapMark {
            at: barrier.at,
            color: BARRIER_COLOR,
            label: String::new(),
            label_below: 0.0,
            radius: BARRIER_MARK,
        })
        .collect()
}

/// The countdown's beats the trumpet plays: 3, 2, 1, then the chord at the green light.
const BEATS: [f64; 4] = [COUNTDOWN - 3.0, COUNTDOWN - 2.0, COUNTDOWN - 1.0, COUNTDOWN];
/// A beat is only played this soon after it's due (s): joining a countdown late, or the
/// clock catching up, plays nothing.
const BEAT_LATE: f64 = 0.3;

/// The trumpet calling a race's (or time trial's) countdown.
fn countdown(
    connection: Res<Connection>,
    state: Res<EventState>,
    effects: Option<Res<Effects>>,
    time: Res<Time<Real>>,
    // The round's start and the beats played of it.
    mut played: Local<(f64, usize)>,
) {
    let Some(effects) = effects else {
        return;
    };
    let Some(round) = connection
        .round
        .as_ref()
        .filter(|r| r.game.race().is_some())
    else {
        return;
    };
    let Phase::Running { start, .. } = round.phase else {
        return;
    };
    if played.0 != start {
        *played = (start, 0);
    }
    let elapsed = elapsed(&connection, &state, start, time.elapsed_secs_f64());
    while let Some(&beat) = BEATS.get(played.1)
        && elapsed >= beat
    {
        played.1 += 1;
        if elapsed < beat + BEAT_LATE {
            effects.call(if played.1 == BEATS.len() {
                Call::Go
            } else {
                Call::Count
            });
        }
    }
}

/// Notices our car going the wrong way round (against the course near where it should
/// be: between the gate last passed and the next).
fn wrong_way(
    connection: Res<Connection>,
    mut state: ResMut<EventState>,
    cars: Query<&Car>,
    time: Res<Time<Real>>,
) {
    let now = time.elapsed_secs_f64();
    let car = cars.single().ok();
    let against = ours(&connection, &mut state)
        .zip(car)
        .and_then(|((_, passed, course), car)| {
            let next = course.next(passed).s;
            let last = if passed % course.gates.len() == 0 {
                0.0
            } else {
                course.next(passed - 1).s
            };
            let p = car.body.position.xz();
            let (_, forward, off) = course.nearest(p, last - 50.0, next + 50.0)?;
            // Off the course (on the way from the grid to a loop's first checkpoint).
            if off > 30.0 {
                return Some(false);
            }
            let velocity = car.body.velocity.xz();
            Some(velocity.length() > WRONG_SPEED && velocity.normalize().dot(forward) < -0.3)
        });
    if against == Some(true) {
        state.wrong_way.get_or_insert(now);
    } else {
        state.wrong_way = None;
    }
}

/// On a race's marker: time trial or race?
fn choose(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    events: Res<Events>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let Some(i) = state.choosing.filter(|_| connection.round.is_none()) else {
        return Ok(());
    };
    let Some(placed) = events
        .list
        .get(i)
        .filter(|p| p.event.kind == EventKind::Race)
    else {
        state.choosing = None;
        return Ok(());
    };
    let event = placed.event.clone();
    let ctx = contexts.ctx_mut()?;
    let racing = connection
        .busy
        .values()
        .filter(|&&e| usize::from(e) == i)
        .count();
    let mut action = None;
    let mut leaving = false;
    Panel::new("race choice", &event.name)
        .place(Place::Right)
        .width(440.0)
        .back(Some("Leave"))
        .show(ctx, |ui| {
            if kit::button_with(ui, "Time trial", "on your own").clicked() {
                action = Some(Action::Trial(i as u16));
            }
            let here = if racing > 0 {
                format!("{racing} here")
            } else {
                "open a lobby".into()
            };
            if kit::button_with(ui, "Race", &here).clicked() {
                action = Some(Action::Enter(i as u16));
            }
            leaving = kit::button(ui, "Leave").clicked();
            kit::note(
                ui,
                "A time trial is against the clock; in a race, whoever opens the lobby sets \
                 the race.",
            );
            kit::section(ui, "Routes");
            for route in &event.routes {
                kit::info(
                    ui,
                    &route.name,
                    &format!(
                        "{}, {:.1} km, {} on the grid",
                        route.kind(),
                        route.length() / 1000.0,
                        route.spots()
                    ),
                );
            }
        });
    if let Some(action) = action {
        state.asked = time.elapsed_secs_f64();
        connection.act(action);
        state.choosing = None;
    }
    if leaving {
        state.choosing = None;
    }
    Ok(())
}

/// A race's or time trial's lobby window, or the bar at the top while it runs.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
    catalogue: Option<Res<crate::catalogue::Current>>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(you), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    let Some(settings) = round.game.race().cloned() else {
        return Ok(());
    };
    let Some(event) = connection.events.get(usize::from(round.event)).cloned() else {
        return Ok(());
    };
    let trial = matches!(round.game, Game::Trial(_));
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    let name = |id: u32| {
        if id == you {
            format!("{} (you)", connection.name)
        } else {
            connection.players.get(&id).cloned().unwrap_or_default()
        }
    };
    let host = round.host == you;
    match &round.phase {
        Phase::Lobby { last } => {
            let mut wanted = settings.clone();
            let racers = round.players.len() + settings.ai.len();
            let spots = (event.routes.get(usize::from(settings.route))).map_or(0, |r| r.spots());
            let mut action = None;
            let mut leaving = false;
            let title = format!("{} ({})", event.name, round.game.title());
            Panel::new("event", &title)
                .place(Place::Right)
                .width(460.0)
                .back(Some("Leave"))
                .show(ctx, |ui| {
                    if trial {
                        if kit::button(ui, "Start").clicked() {
                            action = Some(Action::Start);
                        }
                    } else if !host {
                        kit::note(
                            ui,
                            &format!("Waiting for {} to start the race.", name(round.host)),
                        );
                    } else if racers < 2 {
                        kit::note(
                            ui,
                            "Waiting for another racer: anyone stopping on the marker can join, \
                             or add an AI driver.",
                        );
                    } else if racers > spots {
                        kit::warning(
                            ui,
                            &format!(
                                "{racers} racers, but this route's grid has {spots} spots: pick \
                                 another route."
                            ),
                        );
                    } else if settings.ai.len() > usize::from(round.ai_room) {
                        kit::warning(
                            ui,
                            &format!(
                                "Other races have the server's AI drivers: it takes {} now. \
                                 Remove some, or wait for a race to end.",
                                round.ai_room
                            ),
                        );
                    } else if round.preparing {
                        kit::note(ui, "Preparing the cars…");
                    } else if kit::button(ui, "Start the race").clicked() {
                        action = Some(Action::Start);
                    }
                    leaving = kit::button(ui, "Leave").clicked();
                    if let Some(Outcome::Race(results)) = last {
                        results_table(ui, results);
                    }
                    if !trial {
                        kit::section(ui, "Racers");
                        for &id in &round.players {
                            if id == round.host {
                                kit::info(ui, &name(id), "sets the race");
                            } else if host {
                                let label = format!("{}: let them set it", name(id));
                                if kit::button(ui, &label).clicked() {
                                    action = Some(Action::Host(id));
                                }
                            } else {
                                kit::info(ui, &name(id), "");
                            }
                        }
                    }
                    let catalogue = catalogue.as_ref().map(|c| &****c);
                    settings_rows(ui, &mut wanted, &round, spots, catalogue, &event, host);
                    if !host {
                        kit::note(ui, &format!("{} sets these.", name(round.host)));
                    }
                    if !round.best.is_empty() {
                        let what = match event.routes.get(usize::from(settings.route)) {
                            Some(route) if route.looped => "Best laps",
                            _ => "Best times",
                        };
                        kit::section(ui, &format!("{what} (time trials)"));
                        for (i, best) in round.best.iter().enumerate() {
                            kit::info(ui, &format!("{}. {}", i + 1, best.name), &clock(best.time));
                        }
                    }
                });
            if wanted != settings {
                let game = if trial {
                    Game::Trial(wanted)
                } else {
                    Game::Race(wanted)
                };
                // Shown at once, not only once the server has it.
                if let Some(round) = connection.round.as_mut() {
                    round.game = game.clone();
                }
                connection.act(Action::Game(game));
            }
            if let Some(action) = action {
                connection.act(action);
            }
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running { start, .. } => {
            let elapsed = elapsed(&connection, &state, *start, now);
            let car = cars.single().ok().cloned();
            let lines = race_lines(&connection, &mut state, &round, elapsed, now, car.as_ref());
            let mut action = None;
            let mut leaving = false;
            egui::Area::new(egui::Id::new("race bar"))
                .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_black_alpha(180))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                for line in &lines {
                                    line.show(ui);
                                }
                                ui.horizontal(|ui| {
                                    if trial && ui.small_button("Start again").clicked() {
                                        action = Some(Action::Restart);
                                    }
                                    let leave = if trial { "Stop" } else { "Leave the race" };
                                    leaving = ui.small_button(leave).clicked();
                                });
                            });
                        });
                });
            if let Some(action) = action {
                connection.act(action);
            }
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
    }
    Ok(())
}

/// A line of the bar: text in a colour and size, or an arrow turned this far clockwise
/// from straight up (rad).
pub(super) struct Line {
    text: String,
    color: Color32,
    size: f32,
    arrow: Option<f32>,
}

impl Line {
    pub(super) fn new(text: String, color: Color32, size: f32) -> Self {
        Self {
            text,
            color,
            size,
            arrow: None,
        }
    }

    pub(super) fn arrow(angle: f32) -> Self {
        Self {
            text: String::new(),
            color: GATE_TEXT,
            size: ARROW,
            arrow: Some(angle),
        }
    }

    /// Its text (none for an arrow).
    #[cfg(test)]
    pub(super) fn text(&self) -> String {
        self.text.clone()
    }

    pub(super) fn show(&self, ui: &mut egui::Ui) {
        let Some(angle) = self.arrow else {
            ui.label(RichText::new(&self.text).size(self.size).color(self.color));
            return;
        };
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(self.size, self.size), egui::Sense::hover());
        let c = rect.center();
        let r = self.size / 2.0;
        let along = egui::vec2(angle.sin(), -angle.cos());
        let across = egui::vec2(-along.y, along.x);
        let points = vec![
            c + along * r,
            c - along * r * 0.6 + across * r * 0.7,
            c - along * r * 0.2,
            c - along * r * 0.6 - across * r * 0.7,
        ];
        ui.painter().add(egui::Shape::convex_polygon(
            points,
            self.color,
            egui::Stroke::NONE,
        ));
    }
}

/// The bar's lines while a race runs.
fn race_lines(
    connection: &Connection,
    state: &mut EventState,
    round: &Round,
    elapsed: f64,
    now: f64,
    car: Option<&Car>,
) -> Vec<Line> {
    let white = Color32::WHITE;
    let mut lines = Vec::new();
    let Some(you) = you(connection) else {
        return lines;
    };
    let (Some(standing), Some(settings)) = (round.standing(), round.game.race()) else {
        return lines;
    };
    let trial = matches!(round.game, Game::Trial(_));
    let wrong_way = state.wrong_way;
    let gate_times = state.gate_times.clone();
    let Some(course) = state.course(connection, round) else {
        return lines;
    };
    let route = (connection.events.get(usize::from(round.event)))
        .and_then(|event| event.routes.get(usize::from(settings.route)))
        .map(|route| route.name.clone())
        .unwrap_or_default();
    let Some(me) = standing.racers.iter().find(|r| r.player == you) else {
        return lines;
    };
    let passed = usize::from(me.gates);
    let total = course.total();
    let racing = (elapsed - COUNTDOWN) as f32;
    // The countdown, and "Go!".
    if elapsed < COUNTDOWN {
        let left = (COUNTDOWN - elapsed).ceil() as u32;
        let text = if left > 3 {
            "Get ready".into()
        } else {
            format!("{left}")
        };
        lines.push(Line::new(text, Color32::from_rgb(255, 80, 60), 40.0));
    } else if elapsed < COUNTDOWN + GO_SHOWN && me.finished.is_none() {
        lines.push(Line::new(
            "Go!".into(),
            Color32::from_rgb(80, 255, 80),
            40.0,
        ));
    }
    lines.push(Line::new(route, white, 16.0));
    if let Some(time) = me.finished {
        let place = standing
            .order()
            .iter()
            .position(|&i| standing.racers[i].player == you);
        let text = match place {
            Some(place) if !trial => format!("Finished {}. in {}", place + 1, clock(time)),
            _ => format!("Finished in {}", clock(time)),
        };
        lines.push(Line::new(text, Color32::from_rgb(255, 210, 40), 24.0));
        if let (Some(closes), Some(server)) = (standing.closes, connection.server_time(now)) {
            let left = (closes - server).max(0.0) as u32;
            lines.push(Line::new(
                format!("Waiting for the others: {}:{:02}", left / 60, left % 60),
                white,
                16.0,
            ));
        }
        return lines;
    }
    // Lap, place, the clock.
    let mut top = Vec::new();
    if course.looped {
        let lap = (passed / course.gates.len() + 1).min(usize::from(course.laps));
        top.push(format!("Lap {lap}/{}", course.laps));
    }
    if !trial {
        let order = standing.order();
        let place = order.iter().position(|&i| standing.racers[i].player == you);
        top.push(format!(
            "{}. of {}",
            place.map_or(0, |p| p + 1),
            standing.racers.len()
        ));
    }
    top.push(clock(racing.max(0.0)));
    lines.push(Line::new(top.join("    "), white, 22.0));
    // Laps' times.
    if course.looped && !me.laps.is_empty() {
        let last = clock(*me.laps.last().unwrap());
        let best = clock(me.best_lap().unwrap_or_default());
        lines.push(Line::new(
            format!("Last lap {last}    Best {best}"),
            white,
            16.0,
        ));
    }
    // The gap to the one ahead, at the last gate we both passed.
    if !trial && passed > 0 {
        let order = standing.order();
        let place = order.iter().position(|&i| standing.racers[i].player == you);
        let ahead = place
            .filter(|&p| p > 0)
            .map(|p| &standing.racers[order[p - 1]]);
        if let Some(ahead) = ahead
            && let Some(theirs) = gate_times.get(&(ahead.player, me.gates))
        {
            let gap = (me.at - theirs).max(0.0);
            lines.push(Line::new(
                format!("{} ahead by {gap:.1} s", marked(&ahead.name, ahead.ai)),
                white,
                16.0,
            ));
        }
    }
    // The next gate: how far, which way.
    if let Some(car) = car
        && passed < total
    {
        let gate = course.next(passed);
        let p = car.body.position.xz();
        let to = gate.point - p;
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        // Clockwise from straight ahead, seen from above (z south).
        let angle = forward
            .perp_dot(to.normalize_or(forward))
            .atan2(forward.dot(to.normalize_or(forward)));
        lines.push(Line::arrow(angle));
        let what = if passed + 1 == total {
            "Finish"
        } else {
            "Next gate"
        };
        let gates = format!("{}/{}", passed % course.gates.len(), course.gates.len());
        lines.push(Line::new(
            format!("{what} {:.0} m    Gates {gates}", to.length()),
            GATE_TEXT,
            16.0,
        ));
    }
    if wrong_way.is_some_and(|since| now - since > WRONG_TIME) {
        lines.push(Line::new("Wrong way!".into(), Color32::RED, 28.0));
    }
    lines
}

/// The last round's results, a row each.
fn results_table(ui: &mut egui::Ui, results: &Results) {
    kit::section(ui, &results.route);
    for (i, entry) in results.entries.iter().enumerate() {
        let time = match entry.time {
            Some(time) => clock(time),
            None if entry.left => "Left".into(),
            None => "Didn't finish".into(),
        };
        let best = entry
            .best_lap
            .map(|lap| format!("   best lap {}", clock(lap)))
            .unwrap_or_default();
        kit::info(
            ui,
            &format!("{}. {}", i + 1, marked(&entry.name, entry.ai)),
            &format!("{time}{best}"),
        );
    }
}

/// A racer's name, marked if they're an AI driver.
pub fn marked(name: &str, ai: bool) -> String {
    if ai {
        format!("{name} (AI)")
    } else {
        name.to_string()
    }
}

/// The name of the catalogue's trim `trim` (by its place), for people.
fn trim_name(catalogue: &crate::catalogue::Catalogue, trim: u16) -> String {
    (catalogue.trims.get(usize::from(trim))).map_or_else(String::new, |t| t.name.clone())
}

/// Which cars a race lobby's players race in (the host's to change; a drag race's too):
/// their own, or one of the catalogue's trims lent to everyone. (One row: left and right
/// pick, as the AI drivers' rows do.)
pub(super) fn players_cars(
    ui: &mut egui::Ui,
    cars: &mut race::Cars,
    catalogue: &crate::catalogue::Catalogue,
) {
    kit::section(ui, "Cars");
    let options: Vec<race::Cars> = std::iter::once(race::Cars::Own)
        .chain((0..catalogue.trims.len() as u16).map(race::Cars::Trim))
        .collect();
    kit::pick(ui, "Players drive", cars, &options, |cars| match cars {
        race::Cars::Own => "Their own cars".to_string(),
        race::Cars::Trim(trim) => trim_name(catalogue, trim),
    });
    if *cars != race::Cars::Own {
        kit::note(
            ui,
            "Everyone is lent this car for the race: stock, full and on fresh tires. Your \
             own comes back afterwards as it was.",
        );
    }
}

/// A race lobby's AI drivers (the host's to change): adding one (while the grid's `spots`
/// and the server have room), the difficulty, each one's car and removing one. (Adding
/// comes first, so the button stays where it is, and keeps the focus, as rows come.)
fn ai_drivers(
    ui: &mut egui::Ui,
    settings: &mut race::Settings,
    round: &Round,
    spots: usize,
    catalogue: &crate::catalogue::Catalogue,
) {
    kit::section(ui, "AI drivers");
    let why_not = why_no_ai(settings, round, spots);
    let add = ui
        .add_enabled_ui(why_not.is_none(), |ui| kit::button(ui, "Add AI driver"))
        .inner;
    if let Some(why) = why_not {
        kit::note(ui, &why);
    }
    if !settings.ai.is_empty() {
        let mut level = settings.ai_skill;
        kit::pick(ui, "Difficulty", &mut level, &[0, 1, 2], |i| {
            DIFFICULTIES[usize::from(i)].to_string()
        });
        settings.ai_skill = level;
    }
    let trims: Vec<u16> = (0..catalogue.trims.len() as u16).collect();
    let trim_name = |trim: u16| trim_name(catalogue, trim);
    let mut removed = None;
    for (slot, driver) in settings.ai.iter_mut().enumerate() {
        let name = super::ai::name(slot);
        kit::pick(
            ui,
            &marked(&name, true),
            &mut driver.trim,
            &trims,
            trim_name,
        );
        if kit::button_with(ui, "    Remove", &name).clicked() {
            removed = Some(slot);
        }
    }
    if let Some(slot) = removed {
        settings.ai.remove(slot);
    }
    if add.clicked() {
        settings.ai.push(race::AiDriver {
            trim: settings.new_ai_trim(super::ai::start_trim(catalogue)),
        });
    }
}

/// Why "Add AI driver" is greyed out, if it is: the grid's `spots` taken, the server
/// taking no more, or traffic on (AI drivers and traffic are either-or).
fn why_no_ai(settings: &race::Settings, round: &Round, spots: usize) -> Option<String> {
    let racers = round.players.len() + settings.ai.len();
    if racers >= spots {
        Some(format!("The grid is full ({spots} spots)."))
    } else if settings.ai.len() >= usize::from(round.ai_room) {
        Some("The server takes no more AI drivers now.".to_string())
    } else if settings.traffic {
        Some("Not with traffic.".to_string())
    } else {
        None
    }
}

/// The lobby's settings (the host's to change, read-only for the others): a race's
/// players' cars and AI drivers, then the race's own.
fn settings_rows(
    ui: &mut egui::Ui,
    settings: &mut race::Settings,
    round: &Round,
    spots: usize,
    catalogue: Option<&crate::catalogue::Catalogue>,
    event: &super::Event,
    host: bool,
) {
    let trial = matches!(round.game, Game::Trial(_));
    // (In a scope: rows coming and going in it, as the reason under "Add AI driver" when
    // traffic is turned on, don't change the ids of the rows after it, which would take
    // the focus off "Traffic".)
    if let (false, Some(catalogue)) = (trial, catalogue) {
        ui.add_enabled_ui(host, |ui| {
            players_cars(ui, &mut settings.cars, catalogue);
            ai_drivers(ui, settings, round, spots, catalogue);
        });
    }
    kit::section(ui, "The race");
    ui.add_enabled_ui(host, |ui| race_settings(ui, settings, event, trial));
}

/// The settings, a row each.
fn race_settings(
    ui: &mut egui::Ui,
    settings: &mut race::Settings,
    event: &super::Event,
    trial: bool,
) {
    let routes: Vec<u8> = (0..event.routes.len() as u8).collect();
    kit::pick(ui, "Route", &mut settings.route, &routes, |i| {
        event
            .routes
            .get(usize::from(i))
            .map_or(String::new(), |route| {
                format!(
                    "{} ({}, {:.1} km, {} on the grid)",
                    route.name,
                    route.kind().to_lowercase(),
                    route.length() / 1000.0,
                    route.spots()
                )
            })
    });
    let route = event.routes.get(usize::from(settings.route));
    if route.is_some_and(|route| route.looped) {
        let mut laps = f32::from(settings.laps);
        kit::slider(
            ui,
            "Laps",
            &mut laps,
            f32::from(LAPS.0)..=f32::from(LAPS.1),
            1.0,
            |v| format!("{v:.0}"),
        );
        settings.laps = laps as u8;
    }
    // AI drivers and traffic are either-or (the server keeps the AI drivers).
    let ai = !settings.ai.is_empty();
    ui.add_enabled_ui(!ai, |ui| kit::toggle(ui, "Traffic", &mut settings.traffic));
    if ai {
        kit::note(ui, "Not with AI drivers.");
    }
    if !trial {
        kit::toggle(ui, "Cars collide", &mut settings.collisions);
        kit::note(
            ui,
            "Off: the racers' cars pass through each other (drawn see-through); traffic \
             still counts.",
        );
        kit::toggle(ui, "Racers can reset (R)", &mut settings.resets);
        kit::note(
            ui,
            "A helicopter carries the car back to the last gate passed: it takes a while.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;
    use std::cell::RefCell;

    /// The lobby's rows with the arrows: on "Traffic", right turns it on (greying out "Add
    /// AI driver", with its reason above) and the focus stays there, so left turns it off
    /// again; with an AI driver, "Traffic" is greyed out with its reason.
    #[test]
    fn traffic_and_ai_drivers_grey_each_other_out() {
        let ctx = egui::Context::default();
        crate::menu::style(&ctx);
        crate::menu::nav::hook(&ctx);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let mut events = super::super::parse(super::super::tests::RING).unwrap();
        let event = events.remove(0);
        let catalogue = crate::catalogue::builtin();
        let round = RefCell::new(Round {
            event: 0,
            players: vec![1],
            host: 1,
            game: Game::Race(race::Settings::default()),
            phase: Phase::Lobby { last: None },
            best: Vec::new(),
            ai_room: 3,
            preparing: false,
        });
        let pass = |keys: &[Key]| {
            let mut input = egui::RawInput::default();
            for &key in keys {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
            let _ = ctx.run_ui(input, |root| {
                let mut round = round.borrow_mut();
                let mut settings = round.game.race().unwrap().clone();
                Panel::new("test", "Test").show(root.ctx(), |ui| {
                    let spots = event.routes[0].spots();
                    settings_rows(
                        ui,
                        &mut settings,
                        &round,
                        spots,
                        Some(&catalogue),
                        &event,
                        true,
                    );
                });
                round.game = Game::Race(settings);
            });
        };
        let settings = || round.borrow().game.race().unwrap().clone();
        let why = |settings: &race::Settings| why_no_ai(settings, &round.borrow(), 3);
        pass(&[]);
        pass(&[]);
        // Down past "Players drive", "Add AI driver", "Route" and "Laps".
        for _ in 0..4 {
            pass(&[Key::ArrowDown]);
        }
        assert_eq!(why(&settings()), None);
        pass(&[Key::ArrowRight]);
        pass(&[]);
        assert!(settings().traffic, "on");
        assert_eq!(why(&settings()).as_deref(), Some("Not with traffic."));
        pass(&[Key::ArrowLeft]);
        pass(&[]);
        assert!(!settings().traffic, "off again: the focus stayed on it");
        assert_eq!(settings().cars, race::Cars::Own);
        // With an AI driver, traffic can't be turned on.
        round.borrow_mut().game = Game::Race(race::Settings {
            ai: vec![race::AiDriver { trim: 0 }],
            ..settings()
        });
        pass(&[]);
        pass(&[Key::ArrowRight]);
        pass(&[]);
        assert!(!settings().traffic);
    }
}
