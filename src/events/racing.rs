//! A player's side of races and time trials (the question on a race's marker and the
//! lobby are the server's menus, `race::shown`): the bar at the top while it runs
//! (countdown, lap, place, times, the next gate, wrong way), and how a gate looks on the
//! road (`spawn_gate`: the server's gates, `objects`, and the race editor's).

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::lobby::{EventState, elapsed, leave, you};
use super::race::{self, COUNTDOWN, Course, clock};
use super::round::{Action, Game, Phase, Round};
use crate::audio::effects::{Call, Effects};
use crate::car::Car;
use crate::net::Connection;
use crate::terrain::Terrain;

/// The gates' posts: how tall, how thick, how far past the road's edge (m); the banner's
/// height and depth.
const POST_HEIGHT: f32 = 5.0;
const POST_RADIUS: f32 = 0.2;
const POST_OUT: f32 = 1.0;
const BANNER: f32 = 0.7;
/// Going against the course faster than this (m/s), for this long (s), is the wrong way.
const WRONG_SPEED: f32 = 3.0;
const WRONG_TIME: f64 = 1.5;
/// "Go!" stays this long after the countdown (s).
const GO_SHOWN: f64 = 1.5;
/// The next gate's words in the bar, and its arrow's size (points).
const GATE_TEXT: Color32 = Color32::from_rgb(80, 255, 80);
const ARROW: f32 = 26.0;

pub struct RacingPlugin;

impl Plugin for RacingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (wrong_way, countdown)
                .after(super::lobby::follow)
                .run_if(resource_exists::<Connection>),
        )
        .add_systems(EguiPrimaryContextPass, window);
    }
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

/// A race's or time trial's bar at the top while it runs (its lobby is the server's
/// menu: `menus`).
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(_), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    if round.game.race().is_none() {
        return Ok(());
    }
    let trial = matches!(round.game, Game::Trial(_));
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    match &round.phase {
        Phase::Lobby { .. } => {}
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

/// A racer's name, marked if they're an AI driver.
pub fn marked(name: &str, ai: bool) -> String {
    if ai {
        format!("{name} (AI)")
    } else {
        name.to_string()
    }
}
