//! A player's side of the drag races: the lobby's window (who's in, the AI opponent, the
//! cars, the last timeslip), the bar at the top while a run is on (the tree, the
//! reaction and the times as they come), and the strip in the world while a run is on
//! (so only in its realm): the start and finish lines and the lane markings on the road,
//! the finish's banner, and the Christmas tree between the lanes past the start line, lit
//! as the run's clock says.
//!
//! The tree is shown on our own car's timeline (when the server drives the step our
//! game is at: `Connection::step_time`), not on the server's clock as it comes: so the
//! way to the server and back isn't part of anyone's reaction.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::drag::{
    AMBER, AMBERS, Lane, MARK_NAMES, MARKS, QUARTER, SETTLE, SPEED_MARKS, Settings, Strip,
    Timeslip, Tree, Verdict, judge,
};
use super::lobby::{EventState, elapsed, leave, you};
use super::race::{self, AiDriver, DIFFICULTIES};
use super::racing::{GateParts, Line, marked, spawn_gate};
use super::round::{Action, Game, Outcome, Phase, Play, Round};
use crate::audio::effects::{Call, Effects};
use crate::map::{MapLine, MapLines};
use crate::menu::kit::{self, Panel, Place};
use crate::net::{Connection, Status};
use crate::terrain::{FlatMesh, Terrain};

/// The markings are drawn this far above the road (m), in this white.
const LIFT: f32 = 0.03;
const PAINT: [f32; 4] = [0.85, 0.85, 0.82, 1.0];
/// The start and finish lines' depths, the middle line's width, its dashes' length and
/// how far apart they begin (m).
const START_LINE: f32 = 0.3;
const FINISH_LINE: f32 = 0.8;
const MIDDLE: f32 = 0.12;
const DASH: (f32, f32) = (3.0, 9.0);
/// The markings begin this far before the start line (m).
const BEFORE: f32 = 12.0;
/// The tree stands this far past the start line (m), between the lanes.
const TREE_AHEAD: f32 = 12.0;
/// Its lamps, top down: each one's height (m) and radius (m); the columns are this far
/// either side of the post (m).
const STAGE_LAMPS: [f32; 2] = [3.3, 3.08];
const AMBER_LAMPS: [f32; AMBERS] = [2.76, 2.42, 2.08];
const GREEN_LAMP: f32 = 1.74;
const RED_LAMP: f32 = 1.4;
const LAMP: f32 = 0.14;
const SMALL_LAMP: f32 = 0.075;
const COLUMN: f32 = 0.22;
/// The strip on the map (M).
const MAP_COLOR: [u8; 3] = [205, 255, 50];
/// A beep is only played this soon after its lamp came on (s).
const BEEP_LATE: f64 = 0.3;

pub struct StripPlugin;

impl Plugin for StripPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Decor>()
            .add_systems(
                Update,
                (decor, (lamps, map_strip, beeps))
                    .chain()
                    .after(super::lobby::follow),
            )
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// How long past the green our car's timeline is in `round`'s run (s; negative before
/// it): when the server drives the step our game is at, else its clock as it comes.
pub fn since_green(connection: &Connection, round: &Round, now: f64) -> Option<f64> {
    let run = round.run()?;
    let ours = (connection.last_step()).and_then(|step| connection.step_time(step));
    Some(ours.or_else(|| connection.server_time(now))? - run.green)
}

/// A lamp of a strip's tree: which strip (its event's place in the list), which lane's
/// column, and which lamp.
#[derive(Component)]
struct Lamp {
    event: u16,
    lane: u8,
    kind: LampKind,
}

#[derive(Clone, Copy, PartialEq)]
enum LampKind {
    Stage,
    Amber(u8),
    Green,
    Red,
}

/// The lamps' materials: amber, green and red, each lit and dark.
struct LampLooks {
    amber: [Handle<StandardMaterial>; 2],
    green: [Handle<StandardMaterial>; 2],
    red: [Handle<StandardMaterial>; 2],
}

/// The strips' things in the world, for the strips they're of.
#[derive(Resource, Default)]
struct Decor {
    /// The map's fingerprint and the strips (by their events' places) they were made for.
    shown: Option<(u64, Vec<(u16, Strip)>)>,
    entities: Vec<Entity>,
    looks: Option<LampLooks>,
}

/// A strip of paint on the road from `s.0` to `s.1` metres along `strip` and from
/// `right.0` to `right.1` metres right of its middle, following the ground.
fn paint(mesh: &mut FlatMesh, terrain: &Terrain, strip: &Strip, s: (f32, f32), right: (f32, f32)) {
    let pieces = |from: f32, to: f32, most: f32| {
        let n = ((to - from) / most).ceil().max(1.0) as usize;
        (0..=n).map(move |i| from + (to - from) * i as f32 / n as f32)
    };
    let at = |s: f32, right: f32| {
        let (p, way) = strip.point(s);
        let p = p + Vec2::new(-way.y, way.x) * right;
        let ground = terrain.ground(p.x, p.y, f32::INFINITY).height;
        Vec3::new(p.x, ground + LIFT, p.y)
    };
    let along: Vec<f32> = pieces(s.0, s.1, 1.5).collect();
    let across: Vec<f32> = pieces(right.0, right.1, 0.7).collect();
    for s in along.windows(2) {
        for r in across.windows(2) {
            let corners = [
                at(s[0], r[0]),
                at(s[1], r[0]),
                at(s[1], r[1]),
                at(s[0], r[1]),
            ];
            mesh.triangle([corners[0], corners[1], corners[2]], PAINT);
            mesh.triangle([corners[0], corners[2], corners[3]], PAINT);
        }
    }
}

/// Puts the strip's markings, finish banner and tree in the world while we're in a drag
/// run (its realm), and takes them away when it's over: no other world has them.
fn decor(
    mut commands: Commands,
    connection: Option<Res<Connection>>,
    mut decor: ResMut<Decor>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let strips: Vec<(u16, Strip)> = (connection.as_deref())
        .filter(|c| matches!(c.status, Status::Joined { .. }))
        .and_then(|c| {
            let round = c.round.as_ref().filter(|round| round.run().is_some())?;
            let strip = c.events.get(usize::from(round.event))?.strip.clone()?;
            Some((round.event, strip))
        })
        .into_iter()
        .collect();
    let wanted = (terrain.fingerprint, strips);
    if decor.shown.as_ref() == Some(&wanted) {
        return;
    }
    for entity in decor.entities.drain(..) {
        commands.entity(entity).despawn();
    }
    let decor = &mut *decor;
    let looks = decor.looks.get_or_insert_with(|| {
        let mut pair = |r: f32, g: f32, b: f32| {
            let lit = materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                emissive: LinearRgba::rgb(r, g, b) * 6.0,
                unlit: true,
                ..default()
            });
            let dark = materials.add(StandardMaterial {
                base_color: Color::srgb(r * 0.12, g * 0.12, b * 0.12),
                perceptual_roughness: 0.4,
                ..default()
            });
            [lit, dark]
        };
        LampLooks {
            amber: pair(1.0, 0.62, 0.05),
            green: pair(0.1, 1.0, 0.25),
            red: pair(1.0, 0.08, 0.05),
        }
    });
    let black = materials.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.03),
        perceptual_roughness: 0.8,
        ..default()
    });
    let painted = materials.add(StandardMaterial {
        perceptual_roughness: 0.9,
        ..default()
    });
    let banner = materials.add(StandardMaterial {
        base_color: Color::srgb_u8(255, 210, 40).with_alpha(0.9),
        emissive: Color::srgb_u8(255, 210, 40).to_linear() * 1.5,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let parts = GateParts::new(&mut meshes, &mut materials);
    let (lamp, small) = (
        meshes.add(Sphere::new(LAMP)),
        meshes.add(Sphere::new(SMALL_LAMP)),
    );
    let post = meshes.add(Cylinder::new(0.05, RED_LAMP));
    let head = meshes.add(Cuboid::new(0.84, STAGE_LAMPS[0] - RED_LAMP + 0.4, 0.1));
    for (event, strip) in &wanted.1 {
        // The paint: the start line, the finish line, a line at half way, and the dashes
        // between the lanes.
        let half = strip.width / 2.0;
        let mut mesh = FlatMesh::default();
        paint(
            &mut mesh,
            &terrain,
            strip,
            (-START_LINE, 0.0),
            (-half, half),
        );
        paint(
            &mut mesh,
            &terrain,
            strip,
            (QUARTER, QUARTER + FINISH_LINE),
            (-half, half),
        );
        paint(
            &mut mesh,
            &terrain,
            strip,
            (MARKS[2], MARKS[2] + 0.15),
            (-half, half),
        );
        let mut s = -BEFORE;
        while s + DASH.0 <= QUARTER {
            paint(
                &mut mesh,
                &terrain,
                strip,
                (s, s + DASH.0),
                (-MIDDLE / 2.0, MIDDLE / 2.0),
            );
            s += DASH.1;
        }
        let (start, way) = strip.point(0.0);
        let origin = Vec3::new(start.x, terrain.sample(start.x, start.y).0, start.y);
        let paint = commands
            .spawn((
                Mesh3d(meshes.add(mesh.build_around(origin))),
                MeshMaterial3d(painted.clone()),
                Transform::from_translation(origin),
                NotShadowCaster,
            ))
            .id();
        decor.entities.push(paint);
        // The finish's banner.
        let (finish, forward) = strip.point(QUARTER);
        let gate = race::Gate {
            s: QUARTER,
            point: finish,
            forward,
            width: strip.width,
            half,
        };
        let gate = spawn_gate(&mut commands, &mut meshes, &terrain, &parts, &gate, &banner);
        decor.entities.push(gate);
        // The tree, between the lanes past the start line, its lamps facing the cars:
        // a column for each lane.
        let (at, _) = strip.point(TREE_AHEAD);
        let ground = terrain.ground(at.x, at.y, f32::INFINITY).height;
        let yaw = (-way.x).atan2(-way.y);
        let tree = commands
            .spawn((
                Transform::from_xyz(at.x, ground, at.y).with_rotation(Quat::from_rotation_y(yaw)),
                Visibility::default(),
            ))
            .with_children(|tree| {
                tree.spawn((
                    Mesh3d(post.clone()),
                    MeshMaterial3d(black.clone()),
                    Transform::from_xyz(0.0, RED_LAMP / 2.0, 0.0),
                ));
                let middle = (STAGE_LAMPS[0] + RED_LAMP) / 2.0;
                tree.spawn((
                    Mesh3d(head.clone()),
                    MeshMaterial3d(black.clone()),
                    Transform::from_xyz(0.0, middle, 0.0),
                ));
                for lane in 0..2u8 {
                    let x = if lane == 0 { -COLUMN } else { COLUMN };
                    let mut add = |kind: LampKind, x: f32, y: f32, mesh: &Handle<Mesh>| {
                        let dark = match kind {
                            LampKind::Stage | LampKind::Amber(_) => &looks.amber[1],
                            LampKind::Green => &looks.green[1],
                            LampKind::Red => &looks.red[1],
                        };
                        tree.spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(dark.clone()),
                            Transform::from_xyz(x, y, 0.06),
                            NotShadowCaster,
                            Lamp {
                                event: *event,
                                lane,
                                kind,
                            },
                        ));
                    };
                    for y in STAGE_LAMPS {
                        add(LampKind::Stage, x - 0.09, y, &small);
                        add(LampKind::Stage, x + 0.09, y, &small);
                    }
                    for (i, y) in AMBER_LAMPS.into_iter().enumerate() {
                        add(LampKind::Amber(i as u8), x, y, &lamp);
                    }
                    add(LampKind::Green, x, GREEN_LAMP, &lamp);
                    add(LampKind::Red, x, RED_LAMP, &lamp);
                }
            })
            .id();
        decor.entities.push(tree);
    }
    decor.shown = Some(wanted);
}

/// Whether a lane's lamp is lit: the tree `since` seconds past the green, the lane with a
/// car (`staged`) which left early or not (`red`).
fn lit(kind: LampKind, since: f64, staged: bool, red: bool) -> bool {
    if !staged {
        return false;
    }
    match (kind, Tree::at(since)) {
        (LampKind::Red, _) => red,
        (LampKind::Stage, _) => true,
        (LampKind::Amber(i), Tree::Staged { amber }) => amber == Some(i),
        (LampKind::Green, Tree::Green) => !red,
        _ => false,
    }
}

/// Lights the tree of the strip we're racing on as the run's clock says (dark otherwise).
fn lamps(
    connection: Option<Res<Connection>>,
    decor: Res<Decor>,
    time: Res<Time<Real>>,
    mut lamps: Query<(&Lamp, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let Some(looks) = &decor.looks else {
        return;
    };
    let round = (connection.as_deref()).and_then(|c| Some((c, c.round.as_ref()?)));
    let run = round.and_then(|(connection, round)| {
        let since = since_green(connection, round, time.elapsed_secs_f64())?;
        Some((round.event, round.run()?, since))
    });
    for (lamp, mut material) in &mut lamps {
        let on = run.is_some_and(|(event, run, since)| {
            let lane = run.lanes.get(usize::from(lamp.lane));
            let red = lane.is_some_and(|lane| lane.slip.red_light());
            event == lamp.event && lit(lamp.kind, since, lane.is_some(), red)
        });
        let pair = match lamp.kind {
            LampKind::Stage | LampKind::Amber(_) => &looks.amber,
            LampKind::Green => &looks.green,
            LampKind::Red => &looks.red,
        };
        let wanted = &pair[usize::from(!on)];
        if material.0 != *wanted {
            material.0 = wanted.clone();
        }
    }
}

/// The strip on the map (M) while we're in a drag race's round.
fn map_strip(connection: Option<Res<Connection>>, mut lines: ResMut<MapLines>) {
    let strip = connection.as_deref().and_then(|connection| {
        let round = connection.round.as_ref()?;
        round.game.drag()?;
        let strip = (connection.events.get(usize::from(round.event))?.strip).as_ref()?;
        let finish = strip.point(QUARTER).0;
        Some(vec![strip.line[0], finish])
    });
    let have = lines.0.get("drag").and_then(|lines| lines.first());
    if have.map(|line| &line.points) == strip.as_ref() {
        return;
    }
    match strip {
        Some(points) => {
            let line = MapLine {
                points,
                color: MAP_COLOR,
                width: 5.0,
            };
            lines.0.insert("drag", vec![line]);
        }
        None => {
            lines.0.remove("drag");
        }
    }
}

/// The tree's beeps: one for each amber, the trumpet's chord at the green.
fn beeps(
    connection: Option<Res<Connection>>,
    effects: Option<Res<Effects>>,
    time: Res<Time<Real>>,
    // The run's green and the beats played of it.
    mut played: Local<(f64, usize)>,
) {
    let (Some(connection), Some(effects)) = (connection, effects) else {
        return;
    };
    let Some(round) = connection.round.as_ref() else {
        return;
    };
    let (Some(run), Some(since)) = (
        round.run(),
        since_green(&connection, round, time.elapsed_secs_f64()),
    ) else {
        return;
    };
    if played.0 != run.green {
        *played = (run.green, 0);
    }
    while played.1 <= AMBERS {
        let beat = -AMBER * (AMBERS - played.1) as f64;
        if since < beat {
            break;
        }
        played.1 += 1;
        if since < beat + BEEP_LATE {
            effects.call(if beat == 0.0 { Call::Go } else { Call::Count });
        }
    }
}

/// A drag race's lobby window, or the bar at the top while it runs.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
    catalogue: Option<Res<crate::catalogue::Current>>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(you), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    let Game::Drag(settings) = round.game else {
        return Ok(());
    };
    let Some(event) = connection.events.get(usize::from(round.event)).cloned() else {
        return Ok(());
    };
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
            let mut wanted = settings;
            let mut action = None;
            let mut leaving = false;
            let title = format!("{} ({})", event.name, round.game.title());
            Panel::new("event", &title)
                .place(Place::Right)
                .width(460.0)
                .back(Some("Leave"))
                .show(ctx, |ui| {
                    let two = round.players.len() > 1;
                    if !host {
                        kit::note(
                            ui,
                            &format!("Waiting for {} to start the race.", name(round.host)),
                        );
                    } else if round.preparing {
                        kit::note(ui, "Preparing the cars…");
                    } else if settings.ai.is_some() && round.ai_room == 0 {
                        kit::warning(
                            ui,
                            "Races have all the server's AI drivers now: run without one, or \
                             wait for a race to end.",
                        );
                    } else {
                        let start = match (two, settings.ai.is_some()) {
                            (true, _) => "Start the race",
                            (false, true) => "Race the AI opponent",
                            (false, false) => "Run alone",
                        };
                        if kit::button(ui, start).clicked() {
                            action = Some(Action::Start);
                        }
                    }
                    leaving = kit::button(ui, "Leave").clicked();
                    if let Some(Outcome::Drag(slip)) = last {
                        timeslip(ui, slip);
                    }
                    kit::note(
                        ui,
                        "A quarter mile from a standing start, a lane each. On the line \
                         nothing holds your car but you: wait for the green. Leaving before \
                         it is a red light, and loses.",
                    );
                    kit::section(ui, "Racers");
                    for (lane, &id) in round.players.iter().enumerate() {
                        let side = if lane == 0 { "left lane" } else { "right lane" };
                        if id == round.host || !host {
                            kit::info(ui, &name(id), side);
                        } else {
                            let label = format!("{}: let them set it", name(id));
                            if kit::button_with(ui, &label, side).clicked() {
                                action = Some(Action::Host(id));
                            }
                        }
                    }
                    if !two {
                        match settings.ai {
                            Some(_) => {
                                let name = marked(&super::ai::name(0), true);
                                kit::info(ui, &name, "right lane");
                            }
                            None => kit::note(
                                ui,
                                "Anyone stopping on the marker joins, in the right lane.",
                            ),
                        }
                    }
                    let catalogue = catalogue.as_ref().map(|c| &****c);
                    if let Some(catalogue) = catalogue {
                        ui.add_enabled_ui(host, |ui| {
                            opponent(ui, &mut wanted, &round, catalogue);
                            super::racing::players_cars(ui, &mut wanted.cars, catalogue);
                        });
                    }
                    if !host {
                        kit::note(ui, &format!("{} sets these.", name(round.host)));
                    }
                });
            if wanted != settings {
                // Shown at once, not only once the server has it.
                if let Some(round) = connection.round.as_mut() {
                    round.game = Game::Drag(wanted);
                }
                connection.act(Action::Game(Game::Drag(wanted)));
            }
            if let Some(action) = action {
                connection.act(action);
            }
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running {
            start,
            play: Play::Drag(run),
        } => {
            let since = since_green(&connection, &round, now);
            let settling = elapsed(&connection, &state, *start, now) < SETTLE;
            let ours = run.lanes.iter().position(|lane| lane.player == you);
            let lines = run_lines(&run.lanes, ours, since, settling);
            let mut leaving = false;
            egui::Area::new(egui::Id::new("drag bar"))
                .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_black_alpha(180))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                if let Some(since) = since {
                                    tree(ui, &run.lanes, since);
                                }
                                for line in &lines {
                                    line.show(ui);
                                }
                                leaving = ui.small_button("Leave the drag race").clicked();
                            });
                        });
                });
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        Phase::Running { .. } => {}
    }
    Ok(())
}

/// The lobby's AI opponent (the host's, while alone): on or off, how good, its car.
fn opponent(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    round: &Round,
    catalogue: &crate::catalogue::Catalogue,
) {
    kit::section(ui, "AI opponent");
    if round.players.len() > 1 {
        kit::note(ui, "Not with two players.");
        return;
    }
    let mut on = settings.ai.is_some();
    let can = on || round.ai_room > 0;
    ui.add_enabled_ui(can, |ui| kit::toggle(ui, "Race an AI driver", &mut on));
    if !can {
        kit::note(ui, "The server takes no more AI drivers now.");
    }
    match (on, &mut settings.ai) {
        (true, None) => {
            let trim = match settings.cars {
                race::Cars::Trim(trim) => trim,
                race::Cars::Own => super::ai::start_trim(catalogue),
            };
            settings.ai = Some(AiDriver { trim });
        }
        (false, ai) => *ai = None,
        _ => {}
    }
    if let Some(driver) = &mut settings.ai {
        let mut level = settings.ai_skill;
        kit::pick(ui, "Difficulty", &mut level, &[0, 1, 2], |i| {
            DIFFICULTIES[usize::from(i)].to_string()
        });
        settings.ai_skill = level;
        let trims: Vec<u16> = (0..catalogue.trims.len() as u16).collect();
        kit::pick(ui, "Its car", &mut driver.trim, &trims, |trim| {
            (catalogue.trims.get(usize::from(trim))).map_or_else(String::new, |t| t.name.clone())
        });
        kit::note(
            ui,
            "Stock, full and on fresh tires. A second player stopping on the marker takes \
             its place.",
        );
    }
}

/// A time on the slip.
fn seconds(time: Option<f32>) -> String {
    time.map_or_else(|| "–".into(), |time| format!("{time:.3}"))
}

/// A speed on the slip (given in m/s).
fn kmh(speed: Option<f32>) -> String {
    speed.map_or_else(|| "–".into(), |speed| format!("{:.1}", speed * 3.6))
}

/// The slip's rows: what each is called, and each lane's value (the winner's lane
/// `winner`).
pub fn slip_rows(lanes: &[Lane], winner: Option<u8>) -> Vec<(String, Vec<String>)> {
    let each = |value: &dyn Fn(&Lane) -> String| lanes.iter().map(value).collect::<Vec<_>>();
    let mut rows = vec![
        (String::new(), each(&|lane| marked(&lane.name, lane.ai))),
        (
            "Reaction".into(),
            each(&|lane| match lane.slip.reaction {
                Some(reaction) if reaction < 0.0 => format!("{reaction:.3} red light"),
                reaction => seconds(reaction),
            }),
        ),
    ];
    for (i, name) in MARK_NAMES.into_iter().enumerate() {
        rows.push((name.into(), each(&|lane| seconds(lane.slip.marks[i]))));
        if let Some(j) = SPEED_MARKS.iter().position(|&mark| mark == i) {
            rows.push(("km/h".into(), each(&|lane| kmh(lane.slip.speeds[j]))));
        }
    }
    if lanes.len() > 1 {
        let result = |lane: usize| match winner {
            Some(winner) if usize::from(winner) == lane => "Win".to_string(),
            Some(_) => "–".to_string(),
            None => String::new(),
        };
        rows.push((String::new(), (0..lanes.len()).map(result).collect()));
    }
    rows
}

/// The last run's timeslip: a column for each lane.
fn timeslip(ui: &mut egui::Ui, slip: &Timeslip) {
    kit::section(ui, &format!("Timeslip: {}", slip.text()));
    let rows = slip_rows(&slip.lanes, slip.winner);
    let white = Color32::from_gray(235);
    egui::Grid::new("timeslip")
        .num_columns(1 + slip.lanes.len())
        .spacing(egui::vec2(28.0, 4.0))
        .show(ui, |ui| {
            for (name, values) in rows {
                ui.label(
                    RichText::new(name)
                        .size(15.0)
                        .color(Color32::from_gray(170)),
                );
                for (lane, value) in values.into_iter().enumerate() {
                    let won = slip.winner.is_some_and(|w| usize::from(w) == lane);
                    let color = match () {
                        _ if value.ends_with("red light") => Color32::from_rgb(255, 90, 70),
                        _ if value == "Win" || (won && value.is_empty()) => {
                            Color32::from_rgb(255, 210, 40)
                        }
                        _ => white,
                    };
                    ui.label(RichText::new(value).size(16.0).color(color));
                }
                ui.end_row();
            }
        });
    ui.add_space(6.0);
}

/// The bar's tree, lying on its side: per lane the staging lamps, the three ambers, the
/// green and the red, lit as the tree in the world.
fn tree(ui: &mut egui::Ui, lanes: &[Lane], since: f64) {
    let kinds = [
        LampKind::Stage,
        LampKind::Amber(0),
        LampKind::Amber(1),
        LampKind::Amber(2),
        LampKind::Green,
        LampKind::Red,
    ];
    let (radius, gap) = (9.0, 26.0);
    for lane in lanes {
        let size = egui::vec2(gap * kinds.len() as f32, 2.0 * radius + 6.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        for (i, kind) in kinds.into_iter().enumerate() {
            let on = lit(kind, since, true, lane.slip.red_light());
            let (r, g, b) = match kind {
                LampKind::Stage | LampKind::Amber(_) => (255, 170, 20),
                LampKind::Green => (60, 255, 90),
                LampKind::Red => (255, 50, 40),
            };
            let color = if on {
                Color32::from_rgb(r, g, b)
            } else {
                Color32::from_rgb(r / 6, g / 6, b / 6)
            };
            let centre = rect.left_center() + egui::vec2(gap * (i as f32 + 0.5), 0.0);
            let radius = if kind == LampKind::Stage {
                radius * 0.6
            } else {
                radius
            };
            ui.painter().circle_filled(centre, radius, color);
        }
    }
}

/// The bar's lines while a run is on: what to do, then our reaction and times as they
/// come, and who won once that's known.
fn run_lines(lanes: &[Lane], ours: Option<usize>, since: Option<f64>, settling: bool) -> Vec<Line> {
    let white = Color32::WHITE;
    let gold = Color32::from_rgb(255, 210, 40);
    let mut lines = Vec::new();
    let Some(me) = ours.and_then(|lane| lanes.get(lane)) else {
        return lines;
    };
    let slip = &me.slip;
    match slip.reaction {
        None if settling => lines.push(Line::new("Staging…".into(), white, 18.0)),
        None if since.is_none_or(|since| since < 0.0) => {
            let text = "Staged: first gear, and go on the green";
            lines.push(Line::new(text.into(), white, 18.0));
        }
        None => lines.push(Line::new(
            "Go!".into(),
            Color32::from_rgb(80, 255, 80),
            40.0,
        )),
        Some(reaction) if reaction < 0.0 => {
            let text = format!("Red light: {:.3} s early", -reaction);
            lines.push(Line::new(text, Color32::from_rgb(255, 80, 60), 24.0));
        }
        Some(reaction) => {
            lines.push(Line::new(format!("Reaction {reaction:.3} s"), white, 18.0));
        }
    }
    // The latest mark passed; the clock until the finish.
    let passed = slip.marks.iter().rposition(|mark| mark.is_some());
    if let Some(i) = passed {
        let speed = (SPEED_MARKS.iter().position(|&mark| mark == i))
            .and_then(|j| slip.speeds[j])
            .map_or_else(String::new, |speed| format!(" at {:.0} km/h", speed * 3.6));
        let text = format!("{} {} s{speed}", MARK_NAMES[i], seconds(slip.marks[i]));
        let done = slip.elapsed().is_some();
        lines.push(Line::new(
            text,
            if done { gold } else { white },
            if done { 24.0 } else { 18.0 },
        ));
    }
    if slip.elapsed().is_none()
        && let (Some(reaction), Some(since)) = (slip.reaction, since)
    {
        let running = (since - f64::from(reaction)).max(0.0);
        lines.push(Line::new(format!("{running:.1} s"), white, 22.0));
    }
    // Who won, once it's decided: a red light, or everyone over the line.
    if lanes.len() > 1 {
        let decided = lanes.iter().any(|lane| lane.slip.red_light())
            || lanes.iter().all(|lane| lane.slip.elapsed().is_some());
        let (winner, verdict) = judge(lanes);
        if let (true, Some(winner)) = (decided, winner) {
            let won = Some(usize::from(winner)) == ours;
            let text = match (won, verdict) {
                (true, Verdict::RedLight | Verdict::BothRed) => "You win: they left early",
                (true, _) => "You win!",
                (false, Verdict::RedLight | Verdict::BothRed) => "You lose: you left early",
                (false, _) => "You lose",
            };
            lines.push(Line::new(text.into(), gold, 24.0));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::drag::Slip;

    fn lane(name: &str, reaction: Option<f32>, marks: [Option<f32>; 5]) -> Lane {
        Lane {
            player: 0,
            name: name.into(),
            ai: name == "Rolf",
            left: false,
            slip: Slip {
                reaction,
                marks,
                speeds: [marks[2].map(|_| 29.5), marks[4].map(|_| 36.4)],
            },
        }
    }

    /// The tree's lamps through a run: staged, the ambers one after the other, green;
    /// red (and no green) for the lane that left early; nothing in a lane without a car.
    #[test]
    fn the_lamps_follow_the_tree() {
        let all = [
            LampKind::Stage,
            LampKind::Amber(0),
            LampKind::Amber(1),
            LampKind::Amber(2),
            LampKind::Green,
            LampKind::Red,
        ];
        let on = |since: f64, red: bool| all.map(|kind| lit(kind, since, true, red));
        assert_eq!(on(-3.0, false), [true, false, false, false, false, false]);
        assert_eq!(on(-1.2, false), [true, true, false, false, false, false]);
        assert_eq!(on(-0.7, false), [true, false, true, false, false, false]);
        assert_eq!(on(-0.2, false), [true, false, false, true, false, false]);
        assert_eq!(on(0.1, false), [true, false, false, false, true, false]);
        assert_eq!(on(-0.2, true), [true, false, false, true, false, true]);
        assert_eq!(on(0.1, true), [true, false, false, false, false, true]);
        assert!(all.iter().all(|&kind| !lit(kind, 0.1, false, false)));
    }

    /// The slip's rows and the bar's lines for a run won on the other's red light.
    #[test]
    fn the_slip_and_the_bar_say_how_it_went() {
        let marks = [
            Some(2.615),
            Some(7.223),
            Some(11.046),
            Some(14.356),
            Some(17.171),
        ];
        let lanes = [
            lane("Anna", Some(0.412), marks),
            lane("Rolf", Some(-0.031), [Some(2.7), None, None, None, None]),
        ];
        let rows = slip_rows(&lanes, Some(0));
        let row = |name: &str| {
            let row = rows.iter().find(|row| row.0 == name).unwrap();
            row.1.join(" | ")
        };
        assert_eq!(rows[0].1, ["Anna", "Rolf (AI)"]);
        assert_eq!(row("Reaction"), "0.412 | -0.031 red light");
        assert_eq!(row("60 ft"), "2.615 | 2.700");
        assert_eq!(row("1/4 mile"), "17.171 | –");
        assert_eq!(rows.last().unwrap().1, ["Win", "–"]);
        assert_eq!(rows.iter().filter(|row| row.0 == "km/h").count(), 2);
        assert_eq!(rows[rows.len() - 2].1, ["131.0", "–"]);
        let text = |lines: Vec<Line>| lines.iter().map(Line::text).collect::<Vec<_>>();
        assert_eq!(
            text(run_lines(&lanes, Some(0), Some(18.0), false)),
            [
                "Reaction 0.412 s",
                "1/4 mile 17.171 s at 131 km/h",
                "You win: they left early"
            ]
        );
        assert_eq!(
            text(run_lines(&lanes, Some(1), Some(3.0), false)),
            [
                "Red light: 0.031 s early",
                "60 ft 2.700 s",
                "3.0 s",
                "You lose: you left early"
            ]
        );
        let staged = [lane("Anna", None, [None; 5])];
        assert_eq!(
            text(run_lines(&staged, Some(0), Some(-2.0), true)),
            ["Staging…"]
        );
        assert_eq!(
            text(run_lines(&staged, Some(0), Some(-2.0), false)),
            ["Staged: first gear, and go on the green"]
        );
        assert_eq!(text(run_lines(&staged, Some(0), Some(0.2), false)), ["Go!"]);
    }
}
